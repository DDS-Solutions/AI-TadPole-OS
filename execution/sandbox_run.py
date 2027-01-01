#!/usr/bin/env python3
"""
@docs ARCHITECTURE:Infrastructure:Sandbox

### AI Context Alignment
- **Subsystem**: Infrastructure Automation / sandbox_run
- **Primary Entrypoints**: `create_junction`, `main`

### ⚠️ Invariants & Non-Negotiables
- `[Structural]` Deterministic execution without side effects outside declared scope.

### 🔍 Debugging & Observability
- **Local Errors**: none
- **Telemetry Targets**: `[sandbox_run]`, `[Sandbox]`
"""

import os
import shlex
import sys
import shutil
import subprocess
import uuid
from pathlib import Path

def create_junction(src: Path, dst: Path):
    """Creates a Windows directory junction or unix symlink (non-admin safe)"""
    if os.name == 'nt':
        # Use Windows built-in mklink /j which does not require administrator rights
        cmd = ["cmd", "/c", "mklink", "/j", str(dst), str(src)]
        subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
    else:
        os.symlink(src, dst, target_is_directory=True)

def parse_sandbox_argv(raw_args: list[str]) -> list[str]:
    """Parse CLI arguments safely without a subshell and resolve Windows .cmd/.exe shims."""
    if len(raw_args) > 1:
        argv = list(raw_args)
    else:
        tokens = shlex.split(raw_args[0], posix=(os.name != 'nt'))
        if os.name == 'nt':
            argv = [
                t[1:-1] if len(t) >= 2 and t[0] == t[-1] and t[0] in ('"', "'") else t
                for t in tokens
            ]
        else:
            argv = tokens
    if not argv:
        raise ValueError("Empty sandbox command")
    resolved = shutil.which(argv[0]) or (
        os.name == 'nt' and (shutil.which(f"{argv[0]}.cmd") or shutil.which(f"{argv[0]}.exe"))
    )
    if resolved:
        argv[0] = resolved
    return argv


def main():
    if len(sys.argv) < 2:
        print("Usage: python execution/sandbox_run.py <command_to_run_in_sandbox>")
        sys.exit(1)

    command_to_run = " ".join(sys.argv[1:])
    print(f"[sandbox_run] Executing command in sandbox: {command_to_run}")

    # Resolve workspace paths
    workspace_root = Path(__file__).resolve().parent.parent
    tmp_dir = workspace_root / ".tmp"
    tmp_dir.mkdir(exist_ok=True)

    # Unique sandbox ID
    sandbox_id = f"sandbox_{uuid.uuid4().hex[:8]}"
    sandbox_path = tmp_dir / sandbox_id

    print(f"[Sandbox] Spawning isolated worktree at: {sandbox_path}")

    # Step 1: Create git worktree
    # We use --detach HEAD so we don't pollute the git branch namespace
    try:
        subprocess.run(
            ["git", "worktree", "add", "--detach", str(sandbox_path), "HEAD"],
            cwd=str(workspace_root),
            check=True,
            capture_output=True
        )
    except subprocess.CalledProcessError as e:
        print(f"[Sandbox] Failed to create git worktree: {e.stderr.decode('utf-8', errors='replace')}")
        sys.exit(1)

    cleanup_needed = True

    try:
        # Step 2: Copy unstaged/dirty changes from current workspace to sandbox
        # So we can test local modifications before committing
        status_proc = subprocess.run(
            ["git", "status", "--porcelain"],
            cwd=str(workspace_root),
            capture_output=True,
            check=True
        )
        status_lines = status_proc.stdout.decode('utf-8', errors='replace').splitlines()
        
        for line in status_lines:
            if len(line) < 4:
                continue
            status_code = line[:2]
            rel_file_path = line[3:]
            
            # Source & dest paths
            src_file = workspace_root / rel_file_path
            dst_file = sandbox_path / rel_file_path
            
            # Skip untracked/ignored folders (like .tmp itself or node_modules)
            if any(part in src_file.parts for part in [".tmp", "node_modules", "target", ".git"]):
                continue

            if status_code in (" M", "M ", "A ", " A"):
                if src_file.is_file():
                    dst_file.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(src_file, dst_file)
            elif status_code in (" D", "D "):
                if dst_file.is_file():
                    dst_file.unlink()

        # Step 3: Resource sharing
        # Symlink node_modules to avoid expensive npm install
        main_node_modules = workspace_root / "node_modules"
        sandbox_node_modules = sandbox_path / "node_modules"
        if main_node_modules.exists():
            create_junction(main_node_modules, sandbox_node_modules)

        # Copy local .env file if it exists
        main_env = workspace_root / ".env"
        sandbox_env = sandbox_path / ".env"
        if main_env.is_file():
            shutil.copy2(main_env, sandbox_env)

        # Step 4: Configure environment variables for Cargo target directory sharing
        env = os.environ.copy()
        main_cargo_target = workspace_root / "server-rs" / "target"
        if main_cargo_target.exists():
            env["CARGO_TARGET_DIR"] = str(main_cargo_target.resolve())

        # Step 5: Execute command in the sandbox directory with Process Group isolation
        print(f"[Sandbox] Executing command in isolated process group: {command_to_run}")
        
        # Configure OS-specific process group creation flags
        kwargs = {}
        if os.name == 'nt':
            kwargs['creationflags'] = subprocess.CREATE_NEW_PROCESS_GROUP
        else:
            kwargs['preexec_fn'] = os.setsid

        proc = None
        try:
            argv = parse_sandbox_argv(sys.argv[1:])
            proc = subprocess.Popen(
                argv,
                shell=False,
                cwd=str(sandbox_path),
                env=env,
                **kwargs
            )
            # Wait for execution with safety timeout (default 300 seconds)
            exit_code = proc.wait(timeout=300)
        except subprocess.TimeoutExpired:
            print(f"[Sandbox] Execution timed out after 300s! Terminating process group...")
            if proc:
                if os.name == 'nt':
                    subprocess.run(["taskkill", "/F", "/T", "/PID", str(proc.pid)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
                else:
                    try:
                        os.killpg(os.getpgid(proc.pid), 9)
                    except OSError:
                        pass
            exit_code = 124
        except Exception as e:
            print(f"[Sandbox] Exception during execution: {e}")
            if proc and proc.poll() is None:
                if os.name == 'nt':
                    subprocess.run(["taskkill", "/F", "/T", "/PID", str(proc.pid)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
                else:
                    try:
                        os.killpg(os.getpgid(proc.pid), 9)
                    except OSError:
                        pass
            exit_code = 1

    finally:
        # Step 6: Cleanup worktree
        if cleanup_needed:
            print(f"[Sandbox] Cleaning up worktree at: {sandbox_path}")
            # Windows needs junctions removed first to prevent git worktree prune from choking
            sandbox_node_modules = sandbox_path / "node_modules"
            if sandbox_node_modules.exists():
                if os.name == 'nt':
                    # Remove junction safely using rmdir
                    subprocess.run(["cmd", "/c", "rmdir", str(sandbox_node_modules)], check=False)
                else:
                    sandbox_node_modules.unlink(missing_ok=True)
            
            # Prune git worktree
            subprocess.run(
                ["git", "worktree", "remove", "--force", str(sandbox_path)],
                cwd=str(workspace_root),
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False
            )
            
            # Clean up the branch
            subprocess.run(
                ["git", "worktree", "prune"],
                cwd=str(workspace_root),
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False
            )

    sys.exit(exit_code)

if __name__ == "__main__":
    main()
