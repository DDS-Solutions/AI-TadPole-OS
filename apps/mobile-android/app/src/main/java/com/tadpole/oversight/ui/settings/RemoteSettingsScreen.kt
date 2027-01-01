/**
 * @docs ARCHITECTURE:UI
 * ### AI Assist Note
 * Server-confirmed Android QR pairing and signed dual-key companion session settings.
 * ### 🔍 Debugging & Observability
 * Failure Path: Invalid QR data, pairing rejection, or unreachable control plane.
 * Telemetry Link: Observe the pairing status message and server security traces.
 */
package com.tadpole.oversight.ui.settings

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.QrCodeScanner
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Wifi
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
import androidx.core.content.ContextCompat
import com.tadpole.oversight.AppContainer
import com.tadpole.oversight.security.RemoteProtocol
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RemoteSettingsScreen(appContainer: AppContainer) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val snackbarHostState = remember { SnackbarHostState() }
    val settingsRepository = appContainer.settingsRepository
    val signatureManager = appContainer.biometricSignatureManager
    val deviceId = appContainer.deviceId
    val apiClient = appContainer.apiClient

    var isConnected by remember { mutableStateOf(settingsRepository.isPaired()) }
    var hasPartialKeys by remember { mutableStateOf(signatureManager.hasPartialIdentity()) }
    var nodeAddress by remember { mutableStateOf(settingsRepository.getNodeIp()) }
    var pairedKeyFingerprint by remember {
        mutableStateOf(
            if (settingsRepository.isPaired()) {
                runCatching { signatureManager.getDecisionPublicKeyHex().take(22) }.getOrDefault("")
            } else ""
        )
    }
    var isCameraScannerActive by remember { mutableStateOf(false) }

    val cameraPermissionLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestPermission()
    ) { isGranted ->
        if (isGranted) {
            isCameraScannerActive = true
        } else {
            scope.launch {
                snackbarHostState.showSnackbar("Camera permission required to scan QR code")
            }
        }
    }

    fun handleStartCameraScan() {
        val permissionCheck = ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA)
        if (permissionCheck == PackageManager.PERMISSION_GRANTED) {
            isCameraScannerActive = true
        } else {
            cameraPermissionLauncher.launch(Manifest.permission.CAMERA)
        }
    }

    fun handlePingNode() {
        scope.launch {
            val result = apiClient.pingNodeDetailed(nodeAddress)
            if (result.isSuccess) {
                if (result.isMdnsFallback || nodeAddress.isBlank()) {
                    nodeAddress = result.resolvedAddress
                    settingsRepository.setNodeIp(result.resolvedAddress)
                }
                isConnected = settingsRepository.isPaired()
                snackbarHostState.showSnackbar(result.message)
            } else {
                isConnected = false
                snackbarHostState.showSnackbar(result.message)
            }
        }
    }

    fun handleQrCodeScanned(qrPayload: String) {
        isCameraScannerActive = false
        scope.launch {
            try {
                val parsed = RemoteProtocol.parsePairingQrUri(qrPayload)
                if (!settingsRepository.isPaired() && signatureManager.hasPartialIdentity()) {
                    signatureManager.clearIdentity()
                    hasPartialKeys = false
                }
                val sessionPublicKey = signatureManager.getPublicKeyHex()
                val decisionPublicKey = signatureManager.getDecisionPublicKeyHex()

                isConnected = false
                val paired = apiClient.pairWithNode(
                    nodeIp = parsed.nodeAddress,
                    pairingToken = parsed.token,
                    deviceId = deviceId,
                    deviceName = parsed.deviceName,
                    userName = parsed.userName,
                    publicKey = sessionPublicKey,
                    decisionPublicKey = decisionPublicKey
                )
                if (!paired) {
                    settingsRepository.setPaired(false)
                    snackbarHostState.showSnackbar("Server rejected or could not confirm the pairing challenge")
                    return@launch
                }

                nodeAddress = parsed.nodeAddress
                settingsRepository.setNodeIp(parsed.nodeAddress)
                settingsRepository.setPaired(true)
                pairedKeyFingerprint = decisionPublicKey.take(22)
                isConnected = true
                val modeLabel = if (parsed.nodeAddress.contains(".ts.net") || parsed.nodeAddress.startsWith("100.")) {
                    "Tailscale Mesh"
                } else {
                    "Local Network"
                }
                snackbarHostState.showSnackbar("Server-confirmed pairing via $modeLabel -> ${parsed.nodeAddress}")
            } catch (error: Exception) {
                settingsRepository.setPaired(false)
                isConnected = false
                snackbarHostState.showSnackbar(error.message ?: "Unable to complete pairing")
            }
        }
    }

    fun handleDisconnectAndClear() {
        isConnected = false
        hasPartialKeys = false
        nodeAddress = ""
        pairedKeyFingerprint = ""
        settingsRepository.setPaired(false)
        settingsRepository.setNodeIp("")
        signatureManager.clearIdentity()
        scope.launch {
            snackbarHostState.showSnackbar("Local pairing keys cleared. Revoke server access from Desktop Settings.")
        }
    }

    if (isCameraScannerActive) {
        QrCodeScannerView(
            onQrCodeScanned = { payload -> handleQrCodeScanned(payload) },
            onCloseScanner = { isCameraScannerActive = false }
        )
    } else {
        Scaffold(
            snackbarHost = { SnackbarHost(hostState = snackbarHostState) }
        ) { paddingValues ->
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .background(MaterialTheme.colorScheme.background)
                    .padding(paddingValues)
                    .verticalScroll(rememberScrollState())
                    .padding(16.dp)
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.padding(bottom = 16.dp)
                ) {
                    Icon(
                        imageVector = Icons.Default.Settings,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.secondary,
                        modifier = Modifier.size(28.dp)
                    )
                    Spacer(modifier = Modifier.width(8.dp))
                    Text(
                        text = "Remote Connection Settings",
                        style = MaterialTheme.typography.headlineSmall.copy(
                            fontWeight = FontWeight.Bold,
                            color = MaterialTheme.colorScheme.onBackground
                        )
                    )
                }

                Card(
                    shape = RoundedCornerShape(12.dp),
                    colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Column(modifier = Modifier.padding(16.dp)) {
                        Text(
                            text = "Node Connection & Pairing Status",
                            fontWeight = FontWeight.Bold,
                            fontSize = 15.sp,
                            color = MaterialTheme.colorScheme.onSurface
                        )

                        Spacer(modifier = Modifier.height(8.dp))

                        Surface(
                            color = if (isConnected) MaterialTheme.colorScheme.primary.copy(alpha = 0.15f) else MaterialTheme.colorScheme.error.copy(alpha = 0.15f),
                            shape = RoundedCornerShape(6.dp),
                            modifier = Modifier.fillMaxWidth()
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp)
                            ) {
                                Icon(
                                    imageVector = if (isConnected) Icons.Default.Wifi else Icons.Default.WifiOff,
                                    contentDescription = null,
                                    tint = if (isConnected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error,
                                    modifier = Modifier.size(20.dp)
                                )
                                Spacer(modifier = Modifier.width(8.dp))
                                Column {
                                    Text(
                                        text = if (isConnected) "Connected & Authenticated" else "Not Paired / Disconnected",
                                        color = if (isConnected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error,
                                        fontWeight = FontWeight.Bold,
                                        fontSize = 13.sp
                                    )
                                    if (isConnected && pairedKeyFingerprint.isNotEmpty()) {
                                        Text(
                                            text = "Biometric Key: $pairedKeyFingerprint...",
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            fontSize = 12.sp
                                        )
                                    }
                                }
                            }
                        }

                        Spacer(modifier = Modifier.height(16.dp))

                        Button(
                            onClick = { handlePingNode() },
                            colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.secondary),
                            shape = RoundedCornerShape(8.dp),
                            modifier = Modifier
                                .fillMaxWidth()
                                .defaultMinSize(minHeight = 48.dp)
                        ) {
                            Icon(Icons.Default.Refresh, contentDescription = "Test Server Ping Icon", modifier = Modifier.size(18.dp))
                            Spacer(modifier = Modifier.width(8.dp))
                            Text("Test Server Connection (Ping Node)")
                        }

                        Spacer(modifier = Modifier.height(16.dp))

                        Text(
                            text = "Host Endpoint (Tailscale HTTPS or Local mDNS)",
                            fontSize = 13.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )

                        Spacer(modifier = Modifier.height(8.dp))

                        OutlinedTextField(
                            value = nodeAddress,
                            onValueChange = {
                                nodeAddress = it
                                settingsRepository.setNodeIp(it)
                            },
                            label = { Text("Server Address (https://... or tadpole.local:8000)") },
                            placeholder = { Text("https://node.tailnet.ts.net") },
                            singleLine = true,
                            textStyle = LocalTextStyle.current.copy(
                                fontFamily = FontFamily.Monospace,
                                fontWeight = FontWeight.Bold,
                                fontSize = 14.sp
                            ),
                            modifier = Modifier.fillMaxWidth()
                        )

                        Spacer(modifier = Modifier.height(16.dp))

                        if (isConnected || hasPartialKeys) {
                            OutlinedButton(
                                onClick = { handleDisconnectAndClear() },
                                colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error),
                                shape = RoundedCornerShape(8.dp),
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .defaultMinSize(minHeight = 48.dp)
                            ) {
                                Icon(Icons.Default.Delete, contentDescription = "Clear Pairing Key Icon", modifier = Modifier.size(18.dp))
                                Spacer(modifier = Modifier.width(8.dp))
                                Text(if (isConnected) "Clear Local Pairing Session" else "Reset Local Identity Keys")
                            }
                            if (!isConnected) {
                                Spacer(modifier = Modifier.height(8.dp))
                            }
                        }
                        if (!isConnected) {
                            Button(
                                onClick = { handleStartCameraScan() },
                                colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.primary),
                                shape = RoundedCornerShape(8.dp),
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .defaultMinSize(minHeight = 48.dp)
                            ) {
                                Icon(Icons.Default.QrCodeScanner, contentDescription = "QR Code Scanner Icon")
                                Spacer(modifier = Modifier.width(8.dp))
                                Text("Scan Desktop Pairing QR Code")
                            }
                        }
                    }
                }
            }
        }
    }
}
