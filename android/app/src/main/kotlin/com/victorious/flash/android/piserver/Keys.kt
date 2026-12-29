package com.victorious.flash.android.piserver

import org.bouncycastle.crypto.params.Ed25519PrivateKeyParameters
import org.bouncycastle.crypto.params.X25519PrivateKeyParameters
import java.io.ByteArrayOutputStream
import java.security.SecureRandom
import java.util.Base64

/** Keys made on the phone. Same output as the desktop (x25519-dalek and the ssh-key crate) for the same random bytes. */
object Keys {
    private val b64 = Base64.getEncoder()

    fun random32(rng: SecureRandom = SecureRandom()): ByteArray = ByteArray(32).also(rng::nextBytes)

    /** A WireGuard key pair from 32 random bytes: (private, public), both base64. The private key is kept unclamped, as wg does. */
    fun wgKeypair(random: ByteArray): Pair<String, String> {
        require(random.size == 32)
        val pub = X25519PrivateKeyParameters(random, 0).generatePublicKey().encoded
        return b64.encodeToString(random) to b64.encodeToString(pub)
    }

    /** The WireGuard public key for a base64 private key. */
    fun wgPublic(privateB64: String): String {
        val raw = Base64.getDecoder().decode(privateB64)
        require(raw.size == 32) { "bad WireGuard key" }
        return b64.encodeToString(X25519PrivateKeyParameters(raw, 0).generatePublicKey().encoded)
    }

    /** An Ed25519 SSH key pair from a 32-byte seed: (OpenSSH private key text, `ssh-ed25519 ...` public line). */
    fun sshKeypair(seed: ByteArray, comment: String): Pair<String, String> {
        require(seed.size == 32)
        require(comment.none { it == '\n' || it == '\r' })
        val pub = Ed25519PrivateKeyParameters(seed, 0).generatePublicKey().encoded
        val blob = Ssh().str("ssh-ed25519").bytes(pub).out()

        val priv = Ssh()
        priv.u32(0).u32(0) // check integers; zero, like the ssh-key crate for a key made from a seed
        priv.str("ssh-ed25519").bytes(pub).bytes(seed + pub).str(comment)
        var pad = 1
        while (priv.size() % 8 != 0) priv.raw(byteArrayOf((pad++).toByte()))
        val body = Ssh().raw("openssh-key-v1\u0000".toByteArray()).str("none").str("none").str("").u32(1).bytes(blob).bytes(priv.out()).out()

        val text = StringBuilder("-----BEGIN OPENSSH PRIVATE KEY-----\n")
        b64.encodeToString(body).chunked(70).forEach { text.append(it).append('\n') }
        text.append("-----END OPENSSH PRIVATE KEY-----\n")
        val line = "ssh-ed25519 " + b64.encodeToString(blob) + if (comment.isEmpty()) "" else " $comment"
        return text.toString() to line
    }

    private class Ssh {
        private val o = ByteArrayOutputStream()
        fun u32(v: Int) = apply { o.write(v ushr 24); o.write(v ushr 16); o.write(v ushr 8); o.write(v) }
        fun bytes(b: ByteArray) = apply { u32(b.size); o.write(b) }
        fun str(s: String) = bytes(s.toByteArray(Charsets.UTF_8))
        fun raw(b: ByteArray) = apply { o.write(b) }
        fun size() = o.size()
        fun out(): ByteArray = o.toByteArray()
    }
}
