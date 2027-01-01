/**
 * @docs ARCHITECTURE:UI
 * ### AI Assist Note
 * Biometric approval/rejection surface for Android remote oversight with action-hash + reason
 * signature binding, explicit disconnected/unpaired status, and double-submit protection.
 * ### 🔍 Debugging & Observability
 * Failure Path: Missing strong biometrics, invalidated hardware key, or companion signing failure.
 * Telemetry Link: Observe the companion snackbar and server security traces.
 */
package com.tadpole.oversight.ui.oversight

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Shield
import androidx.compose.material.icons.filled.WifiOff
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import com.tadpole.oversight.data.settings.SettingsRepository
import com.tadpole.oversight.security.BiometricSignatureManager
import com.tadpole.oversight.security.RemoteProtocol
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable

@Serializable
data class PendingApproval(
    val id: String,
    val agentName: String,
    val toolName: String,
    val targetResource: String,
    val rationale: String,
    val timestamp: String,
    val actionHash: String = ""
) {
    fun resolvedActionHash(): String =
        actionHash.trim().ifEmpty {
            RemoteProtocol.computeActionHash(toolName, targetResource, rationale)
        }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ApprovalLedgerScreen(
    viewModel: ApprovalViewModel,
    biometricManager: BiometricSignatureManager,
    settingsRepository: SettingsRepository
) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val scope = rememberCoroutineScope()
    val snackbarHostState = remember { SnackbarHostState() }

    val approvalsList by viewModel.approvalsState.collectAsState()
    val syncState by viewModel.syncState.collectAsState()
    val inFlightIds by viewModel.inFlightIds.collectAsState()
    val userMessage by viewModel.messageState.collectAsState()

    var pendingRejectApproval by remember { mutableStateOf<PendingApproval?>(null) }
    var rejectReasonInput by remember { mutableStateOf("") }

    LaunchedEffect(lifecycleOwner, viewModel) {
        lifecycleOwner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (isActive) {
                viewModel.refreshApprovals()
                delay(3000)
            }
        }
    }

    LaunchedEffect(userMessage) {
        userMessage?.let { msg ->
            snackbarHostState.showSnackbar(msg)
            viewModel.clearMessage()
        }
    }

    fun handleDecisionWithBiometrics(
        approval: PendingApproval,
        decision: String,
        reason: String? = null
    ) {
        if (approval.id in inFlightIds) return
        val activity = context as? FragmentActivity
        if (activity != null && biometricManager.canAuthenticate()) {
            biometricManager.promptBiometricDecision(
                activity = activity,
                approvalId = approval.id,
                decision = decision,
                actionHash = approval.resolvedActionHash(),
                reason = reason,
                onSuccess = { proof ->
                    viewModel.decideItem(approval, decision, proof, reason)
                },
                onError = { error ->
                    scope.launch { snackbarHostState.showSnackbar("Biometric error: $error") }
                },
                onKeyInvalidated = {
                    settingsRepository.setPaired(false)
                    viewModel.markUnpaired()
                }
            )
        } else {
            scope.launch {
                snackbarHostState.showSnackbar("Strong biometric authentication (fingerprint or face) is required")
            }
        }
    }

    pendingRejectApproval?.let { approvalToReject ->
        AlertDialog(
            onDismissRequest = {
                pendingRejectApproval = null
                rejectReasonInput = ""
            },
            title = { Text("Reject ${approvalToReject.toolName}?") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        text = "Optionally provide a signed reason note for the agent audit trail before confirming.",
                        fontSize = 13.sp
                    )
                    OutlinedTextField(
                        value = rejectReasonInput,
                        onValueChange = { rejectReasonInput = it },
                        label = { Text("Reason note (optional)") },
                        singleLine = false,
                        maxLines = 3,
                        modifier = Modifier.fillMaxWidth()
                    )
                }
            },
            confirmButton = {
                Button(
                    onClick = {
                        val note = rejectReasonInput.trim().ifEmpty { null }
                        pendingRejectApproval = null
                        rejectReasonInput = ""
                        handleDecisionWithBiometrics(approvalToReject, "rejected", note)
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
                    modifier = Modifier.defaultMinSize(minHeight = 48.dp)
                ) {
                    Text("Sign & Reject")
                }
            },
            dismissButton = {
                OutlinedButton(
                    onClick = {
                        pendingRejectApproval = null
                        rejectReasonInput = ""
                    },
                    modifier = Modifier.defaultMinSize(minHeight = 48.dp)
                ) {
                    Text("Cancel")
                }
            }
        )
    }

    Scaffold(
        snackbarHost = { SnackbarHost(hostState = snackbarHostState) }
    ) { paddingValues ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .background(MaterialTheme.colorScheme.background)
                .padding(paddingValues)
                .padding(16.dp)
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.padding(bottom = 16.dp)
            ) {
                Icon(
                    imageVector = Icons.Default.Shield,
                    contentDescription = "Oversight Security Shield Icon",
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(28.dp)
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = "Oversight Approval Ledger",
                    style = MaterialTheme.typography.headlineSmall.copy(
                        fontWeight = FontWeight.Bold,
                        color = MaterialTheme.colorScheme.onBackground
                    )
                )
            }

            if (syncState is LedgerSyncState.Disconnected) {
                Surface(
                    color = MaterialTheme.colorScheme.error.copy(alpha = 0.16f),
                    shape = RoundedCornerShape(8.dp),
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(bottom = 12.dp)
                ) {
                    Text(
                        text = (syncState as LedgerSyncState.Disconnected).reason,
                        color = MaterialTheme.colorScheme.error,
                        fontSize = 12.sp,
                        modifier = Modifier.padding(12.dp)
                    )
                }
            }

            if (approvalsList.isEmpty()) {
                EmptyLedgerStateCard(syncState = syncState)
            } else {
                LazyColumn(
                    verticalArrangement = Arrangement.spacedBy(12.dp)
                ) {
                    items(approvalsList, key = { it.id }) { approval ->
                        ApprovalCard(
                            approval = approval,
                            isSubmitting = approval.id in inFlightIds,
                            onApprove = { handleDecisionWithBiometrics(approval, "approved") },
                            onReject = {
                                rejectReasonInput = ""
                                pendingRejectApproval = approval
                            }
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun EmptyLedgerStateCard(syncState: LedgerSyncState) {
    val isConnected = syncState is LedgerSyncState.Connected
    val title = when (syncState) {
        is LedgerSyncState.Unpaired -> "Companion Not Paired"
        is LedgerSyncState.Syncing -> "Connecting to Sovereign Engine..."
        is LedgerSyncState.Disconnected -> "Connection Unavailable"
        is LedgerSyncState.Connected -> "All Approvals Clear"
    }
    val subtitle = when (syncState) {
        is LedgerSyncState.Unpaired -> "Open Remote Setup to scan a pairing QR code from Desktop Settings."
        is LedgerSyncState.Syncing -> "Authenticating paired session key and querying oversight ledger."
        is LedgerSyncState.Disconnected -> syncState.reason
        is LedgerSyncState.Connected -> "No pending agent authorization requests. Swarm telemetry running nominal."
    }
    Box(
        modifier = Modifier.fillMaxSize(),
        contentAlignment = Alignment.Center
    ) {
        Card(
            shape = RoundedCornerShape(16.dp),
            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
            modifier = Modifier.padding(24.dp)
        ) {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                modifier = Modifier.padding(24.dp)
            ) {
                Icon(
                    imageVector = if (isConnected) Icons.Default.Shield else Icons.Default.WifiOff,
                    contentDescription = title,
                    tint = if (isConnected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error,
                    modifier = Modifier.size(48.dp)
                )
                Spacer(modifier = Modifier.height(12.dp))
                Text(
                    text = title,
                    fontWeight = FontWeight.Bold,
                    color = MaterialTheme.colorScheme.onSurface,
                    fontSize = 18.sp
                )
                Spacer(modifier = Modifier.height(6.dp))
                Text(
                    text = subtitle,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 13.sp
                )
            }
        }
    }
}

@Composable
fun ApprovalCard(
    approval: PendingApproval,
    isSubmitting: Boolean = false,
    onApprove: () -> Unit,
    onReject: () -> Unit
) {
    Card(
        shape = RoundedCornerShape(12.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        modifier = Modifier.fillMaxWidth()
    ) {
        Column(modifier = Modifier.padding(16.dp)) {
            Row(
                horizontalArrangement = Arrangement.SpaceBetween,
                modifier = Modifier.fillMaxWidth()
            ) {
                Text(
                    text = approval.agentName,
                    fontWeight = FontWeight.Bold,
                    color = MaterialTheme.colorScheme.primary,
                    fontSize = 16.sp
                )
                Text(
                    text = approval.timestamp,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp
                )
            }

            Spacer(modifier = Modifier.height(6.dp))

            Text(
                text = "Tool: ${approval.toolName}",
                fontWeight = FontWeight.SemiBold,
                fontFamily = FontFamily.Monospace,
                color = MaterialTheme.colorScheme.onSurface,
                fontSize = 14.sp
            )
            Text(
                text = "Target: ${approval.targetResource}",
                fontFamily = FontFamily.Monospace,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                fontSize = 13.sp
            )

            Spacer(modifier = Modifier.height(8.dp))

            Surface(
                color = MaterialTheme.colorScheme.surfaceVariant,
                shape = RoundedCornerShape(6.dp),
                modifier = Modifier.fillMaxWidth()
            ) {
                Text(
                    text = approval.rationale,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 12.sp,
                    modifier = Modifier.padding(8.dp)
                )
            }

            Spacer(modifier = Modifier.height(12.dp))

            Row(
                horizontalArrangement = Arrangement.End,
                modifier = Modifier.fillMaxWidth()
            ) {
                OutlinedButton(
                    onClick = onReject,
                    enabled = !isSubmitting,
                    colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error),
                    modifier = Modifier.defaultMinSize(minHeight = 48.dp)
                ) {
                    Icon(Icons.Default.Close, contentDescription = "Reject request", modifier = Modifier.size(18.dp))
                    Spacer(modifier = Modifier.width(4.dp))
                    Text("Reject")
                }

                Spacer(modifier = Modifier.width(8.dp))

                Button(
                    onClick = onApprove,
                    enabled = !isSubmitting,
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.primary),
                    modifier = Modifier.defaultMinSize(minHeight = 48.dp)
                ) {
                    Icon(Icons.Default.Check, contentDescription = "Approve request", modifier = Modifier.size(18.dp))
                    Spacer(modifier = Modifier.width(4.dp))
                    Text(if (isSubmitting) "Signing..." else "Sign & Approve")
                }
            }
        }
    }
}
