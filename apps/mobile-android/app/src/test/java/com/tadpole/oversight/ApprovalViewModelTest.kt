package com.tadpole.oversight

import com.tadpole.oversight.data.repository.OversightRepositoryContract
import com.tadpole.oversight.data.repository.PendingApprovalsFetchResult
import com.tadpole.oversight.security.SignedDecisionProof
import com.tadpole.oversight.ui.health.AgentHealthStatus
import com.tadpole.oversight.ui.health.AgentHealthViewModel
import com.tadpole.oversight.ui.health.AgentStatus
import com.tadpole.oversight.ui.oversight.ApprovalViewModel
import com.tadpole.oversight.ui.oversight.LedgerSyncState
import com.tadpole.oversight.ui.oversight.PendingApproval
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

private class FakeOversightRepository(
    var paired: Boolean = true,
    var pendingResult: PendingApprovalsFetchResult = PendingApprovalsFetchResult.Connected(emptyList()),
    var agents: List<AgentHealthStatus>? = emptyList(),
    var acceptDecisions: Boolean = true,
    var acceptFreeze: Boolean = true
) : OversightRepositoryContract {
    var lastReason: String? = null
    var lastActionHash: String? = null

    override fun isPaired(): Boolean = paired

    override suspend fun fetchPendingApprovalsResult(): PendingApprovalsFetchResult =
        if (!paired) PendingApprovalsFetchResult.Unpaired else pendingResult

    override suspend fun submitDecision(
        approvalId: String,
        decision: String,
        proof: SignedDecisionProof,
        reason: String?
    ): Boolean {
        lastReason = reason
        lastActionHash = proof.actionHash
        return acceptDecisions
    }

    override suspend fun getAgentHealth(): List<AgentHealthStatus>? = agents

    override suspend fun triggerEmergencyFreeze(): Boolean = acceptFreeze
}

@OptIn(ExperimentalCoroutinesApi::class)
class ApprovalViewModelTest {

    private val testDispatcher = StandardTestDispatcher()

    @Before
    fun setUp() {
        Dispatchers.setMain(testDispatcher)
    }

    @After
    fun tearDown() {
        Dispatchers.resetMain()
    }

    @Test
    fun testApprovalViewModelSurfacesUnpairedAndDisconnectedStates() = runTest(testDispatcher) {
        val repo = FakeOversightRepository(paired = false)
        val vm = ApprovalViewModel(repo)

        vm.refreshApprovals()
        assertEquals(LedgerSyncState.Unpaired, vm.syncState.value)

        repo.paired = true
        repo.pendingResult = PendingApprovalsFetchResult.Disconnected("Bridge disabled")
        vm.refreshApprovals()
        assertTrue(vm.syncState.value is LedgerSyncState.Disconnected)
    }

    @Test
    fun testApprovalViewModelDecideSuccessRemovesItemAndCapturesReason() = runTest(testDispatcher) {
        val item = PendingApproval(
            id = "ovr-77",
            agentName = "Swarm-Alpha",
            toolName = "execute_shell",
            targetResource = "workspace",
            rationale = "Run cargo check",
            timestamp = "12:30:00",
            actionHash = "deadbeef"
        )
        val repo = FakeOversightRepository(
            pendingResult = PendingApprovalsFetchResult.Connected(listOf(item)),
            acceptDecisions = true
        )
        val vm = ApprovalViewModel(repo)

        vm.refreshApprovals()
        assertEquals(LedgerSyncState.Connected, vm.syncState.value)
        assertEquals(1, vm.approvalsState.value.size)

        vm.decideItem(
            approval = item,
            decision = "rejected",
            proof = SignedDecisionProof(1700000100L, "nonce123456789012", "sig", "deadbeef"),
            reason = "Not during maintenance window"
        )
        advanceUntilIdle()

        assertTrue(vm.approvalsState.value.isEmpty())
        assertTrue(vm.inFlightIds.value.isEmpty())
        assertEquals("Not during maintenance window", repo.lastReason)
        assertEquals("deadbeef", repo.lastActionHash)
        assertTrue(vm.messageState.value.orEmpty().contains("Rejected"))

        vm.clearMessage()
        assertNull(vm.messageState.value)
    }

    @Test
    fun testApprovalViewModelServerRejectionRetainsPendingItem() = runTest(testDispatcher) {
        val item = PendingApproval(
            id = "ovr-88",
            agentName = "Swarm-Beta",
            toolName = "delete_file",
            targetResource = "config.toml",
            rationale = "Cleanup",
            timestamp = "12:31:00"
        )
        val repo = FakeOversightRepository(
            pendingResult = PendingApprovalsFetchResult.Connected(listOf(item)),
            acceptDecisions = false
        )
        val vm = ApprovalViewModel(repo)

        vm.refreshApprovals()
        vm.decideItem(
            approval = item,
            decision = "approved",
            proof = SignedDecisionProof(1700000100L, "nonce123456789012", "sig", "abc")
        )
        advanceUntilIdle()

        assertEquals(1, vm.approvalsState.value.size)
        assertTrue(vm.messageState.value.orEmpty().contains("Server rejected"))
    }

    @Test
    fun testAgentHealthViewModelFreezeUpdatesAllAgentsToHalted() = runTest(testDispatcher) {
        val agent = AgentHealthStatus("ag-1", "Orchestrator", AgentStatus.RUNNING, 12, "Compiling")
        val repo = FakeOversightRepository(agents = listOf(agent), acceptFreeze = true)
        val vm = AgentHealthViewModel(repo)

        vm.refreshHealth()
        assertEquals(AgentStatus.RUNNING, vm.agentsState.value.single().status)

        vm.triggerEmergencyFreeze()
        advanceUntilIdle()

        assertEquals(AgentStatus.HALTED, vm.agentsState.value.single().status)
        assertTrue(vm.messageState.value.orEmpty().contains("EMERGENCY PANIC FREEZE"))
    }
}
