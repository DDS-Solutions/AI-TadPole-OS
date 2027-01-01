package com.tadpole.oversight

import com.tadpole.oversight.data.remote.RemoteApiClient
import com.tadpole.oversight.security.RemoteProtocol
import com.tadpole.oversight.ui.oversight.PendingApproval
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class RemoteProtocolAndParserTest {

    @Test
    fun testRequestCanonicalMessageUppercasesMethod() {
        val canonical = RemoteProtocol.requestCanonicalMessage(
            method = "get",
            path = "/v1/remote/oversight/pending",
            timestampSecs = 1700000123L,
            nonce = "abcdef0123456789"
        )
        assertEquals("GET:/v1/remote/oversight/pending:1700000123:abcdef0123456789", canonical)
    }

    @Test
    fun testActionHashAndReasonHashMatchRustGoldenVectors() {
        // Golden SHA-256 vectors verified byte-for-byte against `server-rs/src/security/remote_protocol.rs`
        val actionHash = RemoteProtocol.computeActionHash(
            toolName = "execute_shell",
            targetResource = "Engine/a1",
            rationale = "Run cargo check"
        )
        assertEquals(
            "4c5aa7860915fcbe81c1bca59704f9c2df51950b54d2c29f8647edd7d43cd2a7",
            actionHash
        )

        val reasonHash = RemoteProtocol.computeReasonHash("  Not during maintenance window  ")
        assertEquals(
            "fa5ac2b948c3ee7fea77d1cf07278d0ec1b1119b4fe962228f0088cd900894b8",
            reasonHash
        )

        val canonicalWithoutReason = RemoteProtocol.decisionCanonicalMessage(
            approvalId = "ovr-42",
            decision = "approved",
            timestampSecs = 1700000200L,
            nonce = "0123456789abcdef",
            actionHash = actionHash
        )
        assertEquals("ovr-42:approved:1700000200:0123456789abcdef:$actionHash", canonicalWithoutReason)

        val canonicalWithReason = RemoteProtocol.decisionCanonicalMessage(
            approvalId = "ovr-42",
            decision = "rejected",
            timestampSecs = 1700000200L,
            nonce = "0123456789abcdef",
            actionHash = actionHash,
            reason = "Not during maintenance window"
        )
        assertEquals(
            "ovr-42:rejected:1700000200:0123456789abcdef:$actionHash:$reasonHash",
            canonicalWithReason
        )
    }

    @Test
    fun testPendingApprovalComputesDeterministicFallbackActionHash() {
        val approval = PendingApproval(
            id = "ovr-1",
            agentName = "Alpha",
            toolName = "execute_shell",
            targetResource = "Engine/a1",
            rationale = "Run cargo check",
            timestamp = "12:00:00"
        )
        assertEquals(
            "4c5aa7860915fcbe81c1bca59704f9c2df51950b54d2c29f8647edd7d43cd2a7",
            approval.resolvedActionHash()
        )
    }

    @Test
    fun testParsePairingQrUriValidEncodedPayload() {
        val uri = "tadpole://pair?ip=https%3A%2F%2Fnode.tailnet.ts.net&token=TP-PAIR-0123456789abcdef&user=Jane%20Doe&device=Pixel%209%20Pro"
        val parsed = RemoteProtocol.parsePairingQrUri(uri)
        assertEquals("https://node.tailnet.ts.net", parsed.nodeAddress)
        assertEquals("TP-PAIR-0123456789abcdef", parsed.token)
        assertEquals("Jane Doe", parsed.userName)
        assertEquals("Pixel 9 Pro", parsed.deviceName)
    }

    @Test
    fun testParsePairingQrUriRejectsInvalidSchemeTokenOrInjectedAuthority() {
        assertThrows(IllegalArgumentException::class.java) {
            RemoteProtocol.parsePairingQrUri("https://evil.example/pair?ip=10.0.0.1&token=TP-PAIR-abc")
        }
        assertThrows(IllegalArgumentException::class.java) {
            RemoteProtocol.parsePairingQrUri("tadpole://pair?ip=127.0.0.1:8000&token=BAD-TOKEN")
        }
        assertThrows(IllegalArgumentException::class.java) {
            RemoteProtocol.parsePairingQrUri("tadpole://pair?token=TP-PAIR-abc")
        }
        // LOW-2: Reject userinfo (@) and path injection in QR ip parameter
        assertThrows(IllegalArgumentException::class.java) {
            RemoteProtocol.parsePairingQrUri("tadpole://pair?ip=user%40evil.example&token=TP-PAIR-abc")
        }
        assertThrows(IllegalArgumentException::class.java) {
            RemoteProtocol.parsePairingQrUri("tadpole://pair?ip=https%3A%2F%2Fnode.example%2Fprefix&token=TP-PAIR-abc")
        }
    }

    @Test
    fun testResolveBaseUrlEnforcesNetworkSecurityContractAndAuthorityPort() {
        assertEquals("http://localhost:8000", RemoteApiClient.resolveBaseUrl("localhost"))
        assertEquals("http://127.0.0.1:8000", RemoteApiClient.resolveBaseUrl("127.0.0.1:8000/"))
        assertEquals("http://tadpole.local:8000", RemoteApiClient.resolveBaseUrl("tadpole.local"))
        assertEquals("https://other.local", RemoteApiClient.resolveBaseUrl("other.local"))
        assertEquals("https://node.tailnet.ts.net", RemoteApiClient.resolveBaseUrl("node.tailnet.ts.net"))
        assertEquals("https://10.0.0.1:8443", RemoteApiClient.resolveBaseUrl("10.0.0.1:8443"))
        // LOW-2: Appends default port to authority, never to path suffix
        assertEquals("http://localhost:8000/foo", RemoteApiClient.resolveBaseUrl("http://localhost/foo"))
    }
}
