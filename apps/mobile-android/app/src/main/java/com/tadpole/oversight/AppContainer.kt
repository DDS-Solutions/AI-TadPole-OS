/**
 * @docs ARCHITECTURE:State
 * ### AI Assist Note
 * Process-scoped companion dependency container owning singleton HTTP transport,
 * settings storage, biometric key manager, and oversight repository across Compose tabs.
 * ### 🔍 Debugging & Observability
 * Failure Path: Premature container disposal or unclosed Ktor OkHttp thread pools.
 */
package com.tadpole.oversight

import android.content.Context
import com.tadpole.oversight.data.remote.RemoteApiClient
import com.tadpole.oversight.data.repository.ApprovalRepository
import com.tadpole.oversight.data.settings.SettingsRepository
import com.tadpole.oversight.security.BiometricSignatureManager

class AppContainer(appContext: Context) {
    private val context = appContext.applicationContext

    val settingsRepository: SettingsRepository = SettingsRepository(context)
    val biometricSignatureManager: BiometricSignatureManager = BiometricSignatureManager(context)
    val deviceId: String = settingsRepository.getOrCreateDeviceId()
    val apiClient: RemoteApiClient = RemoteApiClient(
        deviceId = deviceId,
        payloadSigner = biometricSignatureManager::signPayload
    )
    val approvalRepository: ApprovalRepository = ApprovalRepository(
        apiClient = apiClient,
        settingsRepository = settingsRepository
    )

    fun close() {
        apiClient.close()
    }
}
