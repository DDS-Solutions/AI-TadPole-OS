/**
 * @docs ARCHITECTURE:Interface
 *
 * ### AI Context Alignment
 * - **Subsystem**: System Core / App
 * - **Primary Entrypoints**: `App`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Deterministic internal state integrity and strict interface contract compliance.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { useEffect, Suspense, useRef, lazy } from 'react';
import { BrowserRouter as Router, Routes, Route, useLocation, useNavigate, Navigate } from 'react-router-dom';
import { MotionConfig } from 'framer-motion';
import { use_provider_store } from './stores/provider_store';
import { use_settings_store } from './stores/settings_store';
import { use_tab_store } from './stores/tab_store';
import { use_sovereign_store } from './stores/sovereign_store';
import { get_route_by_path } from './constants/routes';
import Dashboard_Layout from './layouts/Dashboard_Layout';
import Error_Boundary from './components/Error_Boundary';

const Detached_Swarm_Pulse = lazy(() => import('./pages/Detached_Swarm_Pulse'));
const Detached_Shell = lazy(() => import('./pages/detached_shell'));
const Detached_Chat = lazy(() => import('./components/SovereignChat').then(module => ({ default: module.SovereignChat })));

import { i18n } from './i18n';

function RouteLoading(): React.ReactElement {
  return (
    <div className="h-full flex flex-col items-center justify-center gap-4 p-8">
      <div className="w-full max-w-2xl space-y-3">
        <div className="h-6 w-48 bg-zinc-800 rounded animate-pulse" />
        <div className="h-4 w-full bg-zinc-800/60 rounded animate-pulse" />
        <div className="h-4 w-5/6 bg-zinc-800/40 rounded animate-pulse" />
        <div className="h-32 w-full bg-zinc-800/30 rounded-lg animate-pulse mt-4" />
        <div className="flex gap-3 mt-4">
          <div className="h-10 w-28 bg-zinc-800/50 rounded animate-pulse" />
          <div className="h-10 w-28 bg-zinc-800/50 rounded animate-pulse" />
        </div>
      </div>
      <span className="text-zinc-600 animate-pulse font-mono text-xs uppercase tracking-widest mt-4">
        {i18n.t('common.loading')}
      </span>
    </div>
  );
}

// Internal component to sync URL with Tab Store
function TabSync(): null {
  const location = useLocation();
  const navigate = useNavigate();
  const open_tab = use_tab_store(s => s.open_tab);
  const active_tab_id = use_tab_store(s => s.active_tab_id);
  const tabs = use_tab_store(s => s.tabs);

  const last_active_tab_id = useRef(active_tab_id);

  useEffect(() => {
    if (location.pathname === '/') {
      void navigate('/dashboard', { replace: true });
      return;
    }

    // 1. Guard: If we are in a detached context (e.g. Sovereign Chat or Detached Shell), 
    // we should NEVER attempt to synchronize the global tab store 
    // as it will trigger a recursive navigation loop with the main window.
    if (location.pathname.startsWith('/detached')) {
      return;
    }

    // 2. Guard: If active_tab_id itself changed, it means the tab store state was updated first
    // (e.g. via tab click or BroadcastChannel sync from another tab/window), and the URL is currently
    // lagging behind and will be updated by useLayoutNavigation. In this case, we must not call open_tab
    // because that would overwrite/revert the active tab back to matching the old location.pathname.
    if (last_active_tab_id.current !== active_tab_id) {
      last_active_tab_id.current = active_tab_id;
      return;
    }

    const route = get_route_by_path(location.pathname);
    if (!route) return;

    // Preventive check: don't trigger open_tab if the active tab already matches the path
    const active_tab = (tabs || []).find(t => t.id === active_tab_id);
    const normalized_target = route.path === '/' ? '/dashboard' : route.path.replace(/\/$/, '');
    const normalized_active = active_tab ? (active_tab.path === '/' ? '/dashboard' : active_tab.path.replace(/\/$/, '')) : null;

    if (normalized_active === normalized_target) {
      return;
    }

    open_tab({
      title: route.label,
      path: route.path,
      icon: route.icon
    });
  }, [location.pathname, navigate, open_tab, active_tab_id, tabs]);

  return null;
}

export default function App(): React.ReactElement {
  const sync_defaults = use_provider_store(state => state.sync_defaults);
  const theme = use_settings_store(state => state.settings.theme);
  const density = use_settings_store(state => state.settings.density);

  useEffect(() => {
    sync_defaults();
  }, [sync_defaults]);

  useEffect(() => {
    const normalized_theme = theme === 'dark' ? 'zinc' : (theme || 'zinc');
    document.documentElement.setAttribute('data-theme', normalized_theme);
    document.documentElement.setAttribute('data-density', density || 'normal');
  }, [theme, density]);

  useEffect(() => {
    const cleanup = use_sovereign_store.getState().initialize_sync_listeners();
    return cleanup;
  }, []);


  return (
    <MotionConfig reducedMotion="user">
      <Router>
        <Error_Boundary name="Global OS Hub">
          <TabSync />
          <Suspense fallback={<RouteLoading />}>
            <Routes>
              {/* Main Application Layout */}
              <Route path="/*" element={<Dashboard_Layout />} />

              {/* Detached Windows (No Layout) */}
              <Route path="/detached-view" element={<Detached_Shell />} />
              <Route path="/detached/swarm-pulse" element={<Detached_Swarm_Pulse />} />
              <Route path="/detached/chat" element={<Detached_Chat isDetachedView={true} />} />

              {/* Error Fallback */}
              <Route path="*" element={<Navigate to="/dashboard" replace />} />
            </Routes>
          </Suspense>
        </Error_Boundary>
      </Router>
    </MotionConfig>
  );
}
