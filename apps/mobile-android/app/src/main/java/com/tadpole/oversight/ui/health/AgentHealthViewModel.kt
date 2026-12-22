/**
 * @docs ARCHITECTURE:UI
 * ### AI Assist Note
 * Lifecycle-scoped ViewModel for Agent Swarm Health telemetry and emergency panic freeze.
 * ### 🔍 Debugging & Observability
 * Failure Path: Signed health fetch error or emergency freeze rejection.
 */
package com.tadpole.oversight.ui.health

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import com.tadpole.oversight.data.repository.OversightRepositoryContract
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

class AgentHealthViewModel(
    private val repository: OversightRepositoryContract
) : ViewModel() {

    private val _agentsState = MutableStateFlow<List<AgentHealthStatus>>(emptyList())
    val agentsState: StateFlow<List<AgentHealthStatus>> = _agentsState.asStateFlow()

    private val _isLoading = MutableStateFlow(true)
    val isLoading: StateFlow<Boolean> = _isLoading.asStateFlow()

    private val _messageState = MutableStateFlow<String?>(null)
    val messageState: StateFlow<String?> = _messageState.asStateFlow()

    suspend fun refreshHealth() {
        try {
            val live = repository.getAgentHealth()
            if (live != null) {
                _agentsState.value = live
            }
        } catch (_: Exception) {
            // Retain last known snapshot across transient network errors
        } finally {
            _isLoading.value = false
        }
    }

    fun triggerEmergencyFreeze() {
        viewModelScope.launch {
            val success = repository.triggerEmergencyFreeze()
            if (success) {
                _agentsState.value = _agentsState.value.map {
                    it.copy(
                        status = AgentStatus.HALTED,
                        activeTask = "Engine dispatch paused (Emergency Freeze)"
                    )
                }
                _messageState.value = "EMERGENCY PANIC FREEZE TRANSMITTED TO SWARM"
            } else {
                _messageState.value = "FAILED TO TRANSMIT EMERGENCY FREEZE - CHECK PAIRING"
            }
        }
    }

    fun clearMessage() {
        _messageState.value = null
    }

    companion object {
        fun factory(repository: OversightRepositoryContract): ViewModelProvider.Factory =
            object : ViewModelProvider.Factory {
                @Suppress("UNCHECKED_CAST")
                override fun <T : ViewModel> create(modelClass: Class<T>): T {
                    require(modelClass.isAssignableFrom(AgentHealthViewModel::class.java)) {
                        "Unknown ViewModel class: ${modelClass.name}"
                    }
                    return AgentHealthViewModel(repository) as T
                }
            }
    }
}
