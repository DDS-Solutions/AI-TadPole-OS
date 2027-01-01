/**
 * @docs ARCHITECTURE:Governance
 * ### AI Assist Note
 * Coordinates remote oversight refresh and server-confirmed hardware-biometric decisions,
 * serializing poll vs. decision mutations via Mutex to prevent stale resurrection or double submits.
 * ### 🔍 Debugging & Observability
 * Failure Path: Polling interruption, unpaired state, or rejected signed decision.
 * Telemetry Link: Observe syncState, messageState, and remote server traces.
 */
package com.tadpole.oversight.ui.oversight

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.tadpole.oversight.data.repository.OversightRepositoryContract
import com.tadpole.oversight.data.repository.PendingApprovalsFetchResult
import com.tadpole.oversight.security.SignedDecisionProof
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

sealed class LedgerSyncState {
    data object Unpaired : LedgerSyncState()
    data object Syncing : LedgerSyncState()
    data object Connected : LedgerSyncState()
    data class Disconnected(val reason: String) : LedgerSyncState()
}

class ApprovalViewModel(
    private val repository: OversightRepositoryContract
) : ViewModel() {

    private val stateMutex = Mutex()

    private val _approvalsState = MutableStateFlow<List<PendingApproval>>(emptyList())
    val approvalsState: StateFlow<List<PendingApproval>> = _approvalsState.asStateFlow()

    private val _syncState = MutableStateFlow<LedgerSyncState>(
        if (repository.isPaired()) LedgerSyncState.Syncing else LedgerSyncState.Unpaired
    )
    val syncState: StateFlow<LedgerSyncState> = _syncState.asStateFlow()

    private val _inFlightIds = MutableStateFlow<Set<String>>(emptySet())
    val inFlightIds: StateFlow<Set<String>> = _inFlightIds.asStateFlow()

    private val _messageState = MutableStateFlow<String?>(null)
    val messageState: StateFlow<String?> = _messageState.asStateFlow()

    suspend fun refreshApprovals() {
        stateMutex.withLock {
            when (val result = repository.fetchPendingApprovalsResult()) {
                is PendingApprovalsFetchResult.Unpaired -> {
                    _approvalsState.value = emptyList()
                    _syncState.value = LedgerSyncState.Unpaired
                }
                is PendingApprovalsFetchResult.Connected -> {
                    val activeInFlight = _inFlightIds.value
                    _approvalsState.value = result.items.filterNot { it.id in activeInFlight }
                    _syncState.value = LedgerSyncState.Connected
                }
                is PendingApprovalsFetchResult.Disconnected -> {
                    _syncState.value = LedgerSyncState.Disconnected(result.reason)
                }
            }
        }
    }

    fun markUnpaired() {
        _approvalsState.value = emptyList()
        _syncState.value = LedgerSyncState.Unpaired
    }

    fun clearMessage() {
        _messageState.value = null
    }

    fun decideItem(
        approval: PendingApproval,
        decision: String,
        proof: SignedDecisionProof,
        reason: String? = null
    ) {
        if (approval.id in _inFlightIds.value) return
        _inFlightIds.update { it + approval.id }

        viewModelScope.launch {
            try {
                stateMutex.withLock {
                    val success = repository.submitDecision(
                        approvalId = approval.id,
                        decision = decision,
                        proof = proof,
                        reason = reason
                    )
                    if (success) {
                        _approvalsState.update { list -> list.filter { it.id != approval.id } }
                        _messageState.value = "Signed & ${decision.replaceFirstChar { it.uppercase() }}: ${approval.id}"
                    } else {
                        _messageState.value = "Server rejected the signed decision for ${approval.id}"
                    }
                }
            } finally {
                _inFlightIds.update { it - approval.id }
            }
        }
    }

    companion object {
        fun factory(repository: OversightRepositoryContract): ViewModelProvider.Factory =
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T {
                    require(modelClass.isAssignableFrom(ApprovalViewModel::class.java)) {
                        "Unknown ViewModel class: ${modelClass.name}"
                    }
                    return ApprovalViewModel(repository) as T
                }
            }
    }
}
