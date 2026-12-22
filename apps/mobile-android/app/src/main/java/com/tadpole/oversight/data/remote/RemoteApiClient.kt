/**
 * @docs ARCHITECTURE:Networking
 * ### AI Assist Note
 * Signed Android companion transport for remote pairing, oversight, and health polling.
 * ### 🔍 Debugging & Observability
 * Failure Path: Pairing rejection, stale proof, TLS policy denial, or unreachable engine.
 * Telemetry Link: Search `TadpoleRemote` in Android logs.
 */
package com.tadpole.oversight.data.remote

import com.tadpole.oversight.security.RemoteProtocol
import com.tadpole.oversight.security.SignedDecisionProof
import com.tadpole.oversight.ui.health.AgentHealthStatus
import com.tadpole.oversight.ui.oversight.PendingApproval
import io.ktor.client.*
import io.ktor.client.engine.okhttp.*
import io.ktor.client.plugins.contentnegotiation.*
import io.ktor.client.request.*
import io.ktor.client.statement.*
import io.ktor.http.*
import io.ktor.serialization.kotlinx.json.*
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.util.UUID

data class PingResult(
    val isSuccess: Boolean,
    val resolvedAddress: String,
    val message: String,
    val isMdnsFallback: Boolean = false
)

class RemoteApiClient(
    private val deviceId: String? = null,
    private val payloadSigner: ((String) -> String)? = null
) {

    private val jsonParser = Json {
        ignoreUnknownKeys = true
        prettyPrint = true
    }

    private val client = HttpClient(OkHttp) {
        install(ContentNegotiation) {
            json(jsonParser)
        }
        engine {
            config {
                connectTimeout(5, java.util.concurrent.TimeUnit.SECONDS)
                readTimeout(5, java.util.concurrent.TimeUnit.SECONDS)
                writeTimeout(5, java.util.concurrent.TimeUnit.SECONDS)
            }
        }
    }

    fun close() {
        client.close()
    }

    suspend fun pingNode(nodeIp: String): Boolean {
        return try {
            val baseUrl = resolveBaseUrl(nodeIp)
            val response = client.get("$baseUrl/v1/remote/ping")
            response.status.isSuccess()
        } catch (_: Exception) {
            false
        }
    }

    suspend fun pingNodeDetailed(primaryAddress: String): PingResult {
        val target = primaryAddress.trim().ifBlank { DEFAULT_FALLBACK_HOST }
        val resolvedPrimary = resolveBaseUrl(target)

        if (pingNode(resolvedPrimary)) {
            return PingResult(
                isSuccess = true,
                resolvedAddress = resolvedPrimary,
                message = "Node reachable at $resolvedPrimary"
            )
        }

        val mdnsCandidates = listOf(
            "tadpole.local:8000",
            "tadpole-os.local:8000",
            "localhost:8000",
            "127.0.0.1:8000"
        ).filter { resolveBaseUrl(it) != resolvedPrimary }

        for (candidate in mdnsCandidates) {
            val candidateUrl = resolveBaseUrl(candidate)
            if (pingNode(candidateUrl)) {
                return PingResult(
                    isSuccess = true,
                    resolvedAddress = candidateUrl,
                    message = "Discovered local node at $candidateUrl",
                    isMdnsFallback = true
                )
            }
        }

        return PingResult(
            isSuccess = false,
            resolvedAddress = resolvedPrimary,
            message = "Unable to reach $resolvedPrimary. Check server-rs status, bridge toggle, and HTTPS/mDNS config."
        )
    }

    private fun HttpRequestBuilder.applySignedProof(method: HttpMethod, path: String) {
        val pairedDeviceId = requireNotNull(deviceId) { "Companion device is not paired" }
        val signer = requireNotNull(payloadSigner) { "Companion signing identity is unavailable" }
        val timestamp = System.currentTimeMillis() / 1000
        val nonce = UUID.randomUUID().toString().replace("-", "")
        val canonical = RemoteProtocol.requestCanonicalMessage(
            method = method.value,
            path = path,
            timestampSecs = timestamp,
            nonce = nonce
        )
        header("X-Device-Id", pairedDeviceId)
        header("X-Timestamp", timestamp.toString())
        header("X-Nonce", nonce)
        header("X-Signature", signer(canonical))
    }

    suspend fun fetchPendingApprovals(nodeIp: String): List<PendingApproval>? {
        return try {
            val baseUrl = resolveBaseUrl(nodeIp)
            val path = "/v1/remote/oversight/pending"
            val response = client.get("$baseUrl$path") {
                applySignedProof(HttpMethod.Get, path)
            }
            if (response.status.isSuccess()) {
                val bodyText = response.bodyAsText()
                jsonParser.decodeFromString<List<PendingApproval>>(bodyText)
            } else {
                android.util.Log.w("TadpoleRemote", "Pending approvals returned ${response.status}")
                null
            }
        } catch (e: Exception) {
            android.util.Log.e("TadpoleRemote", "Failed to fetch pending approvals: ${e.message}", e)
            null
        }
    }

    suspend fun fetchAgentHealth(nodeIp: String): List<AgentHealthStatus>? {
        return try {
            val baseUrl = resolveBaseUrl(nodeIp)
            val path = "/v1/remote/agents/health"
            val response = client.get("$baseUrl$path") {
                applySignedProof(HttpMethod.Get, path)
            }
            if (response.status.isSuccess()) {
                val bodyText = response.bodyAsText()
                jsonParser.decodeFromString<List<AgentHealthStatus>>(bodyText)
            } else {
                android.util.Log.w("TadpoleRemote", "Agent health returned ${response.status}")
                null
            }
        } catch (e: Exception) {
            android.util.Log.e("TadpoleRemote", "Failed to fetch agent health: ${e.message}", e)
            null
        }
    }

    suspend fun pairWithNode(
        nodeIp: String,
        pairingToken: String,
        deviceId: String,
        deviceName: String,
        userName: String,
        publicKey: String,
        decisionPublicKey: String
    ): Boolean {
        return try {
            val baseUrl = resolveBaseUrl(nodeIp)
            val response = client.post("$baseUrl/v1/remote/pair") {
                contentType(ContentType.Application.Json)
                setBody(buildJsonObject {
                    put("token", pairingToken)
                    put("device_id", deviceId)
                    put("device_name", deviceName)
                    put("user_name", userName)
                    put("public_key", publicKey)
                    put("decision_public_key", decisionPublicKey)
                })
            }
            response.status == HttpStatusCode.Created || response.status == HttpStatusCode.OK
        } catch (e: Exception) {
            android.util.Log.e("TadpoleRemote", "Pairing failed: ${e.message}", e)
            false
        }
    }

    suspend fun submitRemoteDecision(
        nodeIp: String,
        approvalId: String,
        decision: String,
        proof: SignedDecisionProof,
        reason: String? = null
    ): Boolean {
        return try {
            val baseUrl = resolveBaseUrl(nodeIp)
            val pairedDeviceId = requireNotNull(deviceId) { "Companion device is not paired" }
            val response = client.post("$baseUrl/v1/remote/oversight/decide") {
                contentType(ContentType.Application.Json)
                header("X-Device-Id", pairedDeviceId)
                setBody(buildJsonObject {
                    put("approval_id", approvalId)
                    put("decision", decision)
                    put("decided_by", pairedDeviceId)
                    put("signature", proof.signature)
                    put("timestamp", proof.timestamp)
                    put("nonce", proof.nonce)
                    if (proof.actionHash.isNotBlank()) {
                        put("action_hash", proof.actionHash)
                    }
                    if (!reason.isNullOrBlank()) {
                        put("reason", reason.trim())
                    }
                })
            }
            response.status.isSuccess()
        } catch (e: Exception) {
            android.util.Log.e("TadpoleRemote", "Decision submit failed: ${e.message}", e)
            false
        }
    }

    suspend fun triggerEmergencyFreeze(nodeIp: String): Boolean {
        return try {
            val baseUrl = resolveBaseUrl(nodeIp)
            val path = "/v1/remote/agents/halt"
            val response = client.post("$baseUrl$path") {
                contentType(ContentType.Application.Json)
                applySignedProof(HttpMethod.Post, path)
            }
            response.status.isSuccess()
        } catch (e: Exception) {
            android.util.Log.e("TadpoleRemote", "Emergency freeze failed: ${e.message}", e)
            false
        }
    }

    companion object {
        const val DEFAULT_FALLBACK_HOST = "tadpole.local:8000"

        private val CLEARTEXT_ALLOWED_HOSTS = setOf(
            "localhost",
            "127.0.0.1",
            "10.0.2.2",
            "tadpole.local",
            "tadpole-os.local"
        )

        /**
         * Resolves user/QR endpoint inputs into a normalized base URL (HIGH-1 / LOW-2):
         * - Explicit `http://` or `https://` is preserved verbatim (port check on authority only).
         * - Bare hosts whitelisted in `network_security_config.xml` default to `http://` on `:8000`.
         * - All other hosts default to `https://` to enforce TLS on external/mesh routes.
         */
        fun resolveBaseUrl(nodeIp: String): String {
            val trimmed = nodeIp.trim().ifBlank { DEFAULT_FALLBACK_HOST }
            val (scheme, remainder) = when {
                trimmed.startsWith("http://", ignoreCase = true) -> "http://" to trimmed.substring(7)
                trimmed.startsWith("https://", ignoreCase = true) -> "https://" to trimmed.substring(8)
                else -> {
                    val hostOnly = trimmed.substringBefore("/").substringBefore(":").lowercase()
                    val schemeChoice = if (hostOnly in CLEARTEXT_ALLOWED_HOSTS) "http://" else "https://"
                    schemeChoice to trimmed
                }
            }
            val cleanRemainder = remainder.trimEnd('/')
            val slashIdx = cleanRemainder.indexOf('/')
            val authority = if (slashIdx >= 0) cleanRemainder.substring(0, slashIdx) else cleanRemainder
            val pathSuffix = if (slashIdx >= 0) cleanRemainder.substring(slashIdx) else ""
            val normalizedAuthority = if (scheme == "https://" || authority.contains(":")) {
                authority
            } else {
                "$authority:8000"
            }
            return "$scheme$normalizedAuthority$pathSuffix"
        }
    }
}
