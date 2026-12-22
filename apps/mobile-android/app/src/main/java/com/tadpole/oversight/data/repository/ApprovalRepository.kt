/**
 * @docs ARCHITECTURE:Governance
 * ### AI Assist Note
 * Bridges signed companion decisions and health checks to the authoritative oversight API,
 * surfacing explicit pairing/connectivity state rather than masking errors as empty queues.
 * ### 🔍 Debugging & Observability
 * Failure Path: Signed decision rejection, unpaired state, or pending-ledger fetch failure.
 * Telemetry Link: Search `Remote Oversight` in server traces.
 */
package com.tadpole.oversight.data.repository

import com.tadpole.oversight.data.remote.RemoteApiClient
import com.tadpole.oversight.data.settings.SettingsRepository
import com.tadpole.oversight.security.SignedDecisionProof
import com.tadpole.oversight.ui.health.AgentHealthStatus
import com.tadpole.oversight.ui.oversight.PendingApproval

sealed class PendingApprovalsFetchResult {
    data object Unpaired : PendingApprovalsFetchResult()
    data class Connected(val items: List<PendingApproval>) : PendingApprovalsFetchResult()
    data class Disconnected(val reason: String) : PendingApprovalsFetchResult()
}

interface OversightRepositoryContract {
    fun isPaired(): Boolean
    suspend fun fetchPendingApprovalsResult(): PendingApprovalsFetchResult
    suspend fun submitDecision(
        approvalId: String,
        decision: String,
        proof: SignedDecisionProof,
        reason: String? = null
    ): Boolean
    suspend fun getAgentHealth(): List<AgentHealthStatus>?
    suspend fun triggerEmergencyFreeze(): Boolean
}

class ApprovalRepository(
    private val apiClient: RemoteApiClient,
    private val settingsRepository: SettingsRepository
) : OversightRepositoryContract {

    override fun isPaired(): Boolean = settingsRepository.isPaired()

    override suspend fun fetchPendingApprovalsResult(): PendingApprovalsFetchResult {
        if (!settingsRepository.isPaired()) {
            return PendingApprovalsFetchResult.Unpaired
        }
        val nodeIp = settingsRepository.getNodeIp()
        val items = apiClient.fetchPendingApprovals(nodeIp)
        return if (items != null) {
            PendingApprovalsFetchResult.Connected(items)
        } else {
            PendingApprovalsFetchResult.Disconnected(
                "Unable to reach $nodeIp — device may be revoked, offline, or bridge disabled."
            )
        }
    }

    override suspend fun submitDecision(
        approvalId: String,
        decision: String,
        proof: SignedDecisionProof,
        reason: String?
    ): Boolean {
        val nodeIp = settingsRepository.getNodeIp()
        return apiClient.submitRemoteDecision(
            nodeIp = nodeIp,
            approvalId = approvalId,
            decision = decision,
            proof = proof,
            reason = reason
        )
    }

    override suspend fun getAgentHealth(): List<AgentHealthStatus>? {
        if (!settingsRepository.isPaired()) return null
        val nodeIp = settingsRepository.getNodeIp()
        return apiClient.fetchAgentHealth(nodeIp)
    }

    override suspend fun triggerEmergencyFreeze(): Boolean {
        if (!settingsRepository.isPaired()) return false
        val nodeIp = settingsRepository.getNodeIp()
        return apiClient.triggerEmergencyFreeze(nodeIp)
    }
}
