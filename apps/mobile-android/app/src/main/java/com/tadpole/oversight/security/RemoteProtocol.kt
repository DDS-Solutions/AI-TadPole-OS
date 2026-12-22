/**
 * @docs ARCHITECTURE:Security:RemoteProtocol
 * ### AI Assist Note
 * Pure JVM-testable canonical signing formats, SHA-256 action/reason hashing, and strict QR URI parsing
 * synchronized byte-for-byte with `server-rs/src/security/remote_protocol.rs`.
 * ### 🔍 Debugging & Observability
 * Failure Path: Canonical message divergence or malformed `tadpole://pair` QR payload.
 */
package com.tadpole.oversight.security

import java.net.URI
import java.net.URLDecoder
import java.nio.charset.StandardCharsets
import java.security.MessageDigest

data class ParsedPairingQr(
    val nodeAddress: String,
    val token: String,
    val userName: String,
    val deviceName: String
)

object RemoteProtocol {

    /**
     * Canonical request signature payload for GET/POST header-authenticated remote routes.
     * Must match `server-rs/src/security/remote_protocol.rs::verify_paired_request`.
     */
    fun requestCanonicalMessage(
        method: String,
        path: String,
        timestampSecs: Long,
        nonce: String
    ): String = "${method.uppercase()}:$path:$timestampSecs:$nonce"

    /**
     * Canonical oversight decision payload binding approval ID, decision, freshness, action hash,
     * and optional rejection/approval reason hash.
     * Must match `server-rs/src/security/remote_protocol.rs::verify_remote_decision_signature`.
     */
    fun decisionCanonicalMessage(
        approvalId: String,
        decision: String,
        timestampSecs: Long,
        nonce: String,
        actionHash: String,
        reason: String? = null
    ): String {
        val cleanHash = actionHash.trim()
        val cleanReason = reason?.trim().orEmpty()
        return when {
            cleanHash.isNotEmpty() && cleanReason.isNotEmpty() ->
                "$approvalId:$decision:$timestampSecs:$nonce:$cleanHash:${computeReasonHash(cleanReason)}"
            cleanHash.isNotEmpty() ->
                "$approvalId:$decision:$timestampSecs:$nonce:$cleanHash"
            cleanReason.isNotEmpty() ->
                "$approvalId:$decision:$timestampSecs:$nonce::${computeReasonHash(cleanReason)}"
            else ->
                "$approvalId:$decision:$timestampSecs:$nonce"
        }
    }

    /**
     * SHA-256 hex digest over `toolName|targetResource|rationale`.
     * Must match `server-rs/src/security/remote_protocol.rs::compute_action_hash`.
     */
    fun computeActionHash(toolName: String, targetResource: String, rationale: String): String {
        val digest = MessageDigest.getInstance("SHA-256")
        digest.update(toolName.toByteArray(StandardCharsets.UTF_8))
        digest.update("|".toByteArray(StandardCharsets.UTF_8))
        digest.update(targetResource.toByteArray(StandardCharsets.UTF_8))
        digest.update("|".toByteArray(StandardCharsets.UTF_8))
        digest.update(rationale.toByteArray(StandardCharsets.UTF_8))
        return digest.digest().joinToString("") { "%02x".format(it.toInt() and 0xff) }
    }

    /**
     * SHA-256 hex digest over trimmed `reason`.
     * Must match `server-rs/src/security/remote_protocol.rs::compute_reason_hash`.
     */
    fun computeReasonHash(reason: String): String {
        val digest = MessageDigest.getInstance("SHA-256")
        digest.update(reason.trim().toByteArray(StandardCharsets.UTF_8))
        return digest.digest().joinToString("") { "%02x".format(it.toInt() and 0xff) }
    }

    /**
     * Parses and validates a `tadpole://pair?ip=...&token=...&user=...&device=...` QR payload.
     */
    fun parsePairingQrUri(rawPayload: String): ParsedPairingQr {
        val trimmed = rawPayload.trim()
        val uri = try {
            URI(trimmed)
        } catch (err: Exception) {
            throw IllegalArgumentException("Malformed QR URI: ${err.message}", err)
        }
        require(uri.scheme == "tadpole" && uri.host == "pair") {
            "QR code is not a Tadpole companion pairing challenge"
        }

        val params = parseQueryParams(uri.rawQuery.orEmpty())
        val nodeAddress = params["ip"]?.trim().orEmpty()
        validateNodeAddress(nodeAddress)

        val token = params["token"]?.trim().orEmpty()
        require(token.startsWith("TP-PAIR-")) {
            "Pairing QR code is missing a valid one-time challenge token"
        }
        val userName = params["user"]?.trim().orEmpty().ifEmpty { "Sovereign Operator" }
        val deviceName = params["device"]?.trim().orEmpty().ifEmpty { "Android Companion Device" }

        return ParsedPairingQr(
            nodeAddress = nodeAddress,
            token = token,
            userName = userName,
            deviceName = deviceName
        )
    }

    private fun validateNodeAddress(address: String) {
        require(address.isNotEmpty()) {
            "Pairing QR code is missing the server address"
        }
        require(!address.any { it.isWhitespace() } && !address.contains('@') && !address.contains('?') && !address.contains('#')) {
            "Pairing QR server address contains disallowed URI characters"
        }
        val probe = if (address.startsWith("http://", ignoreCase = true) || address.startsWith("https://", ignoreCase = true)) {
            address
        } else {
            "https://$address"
        }
        val parsed = try {
            URI(probe)
        } catch (err: Exception) {
            throw IllegalArgumentException("Invalid pairing server address: ${err.message}", err)
        }
        require(!parsed.host.isNullOrBlank()) {
            "Pairing QR server address must specify a valid host"
        }
        require(parsed.path.isNullOrEmpty() || parsed.path == "/") {
            "Pairing QR server address must not contain a path"
        }
    }

    private fun parseQueryParams(rawQuery: String): Map<String, String> {
        if (rawQuery.isBlank()) return emptyMap()
        val result = LinkedHashMap<String, String>()
        for (pair in rawQuery.split('&')) {
            if (pair.isBlank()) continue
            val idx = pair.indexOf('=')
            val rawKey = if (idx >= 0) pair.substring(0, idx) else pair
            val rawVal = if (idx >= 0) pair.substring(idx + 1) else ""
            val key = URLDecoder.decode(rawKey, StandardCharsets.UTF_8.name())
            val value = URLDecoder.decode(rawVal, StandardCharsets.UTF_8.name())
            result[key] = value
        }
        return result
    }
}
