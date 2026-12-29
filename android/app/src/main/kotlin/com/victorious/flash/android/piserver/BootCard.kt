package com.victorious.flash.android.piserver

import com.victorious.flash.android.otg.BlockDevice
import java.io.IOException
import java.security.MessageDigest

/** Puts the Pi server files on a freshly written card's boot partition, and reads what the Pi leaves there after first boot. */
object BootCard {
    /** The only paths this app writes. Same list as the desktop helper. */
    val ALLOWED = listOf("user-data", "network-config", "meta-data", "victorious/headscale.deb")
    const val SERVER_PUB = "victorious-wireguard-server.pub"
    const val RESULT = "victorious-setup-result.txt"

    /** Writes [files], flushes the card, then reads every file back from a fresh look at the card and compares SHA-256. */
    fun inject(dev: BlockDevice, files: Map<String, ByteArray>) {
        require(files.isNotEmpty())
        for (k in files.keys) require(k in ALLOWED) { "not an allowed boot file: $k" }
        val v = FatVolume.open(dev)
        for ((path, data) in files) v.writeFile(path, data)
        v.flush()
        dev.sync()
        val again = FatVolume.open(dev)
        for ((path, data) in files) {
            val back = again.readFile(path) ?: throw IOException("$path is missing from the card after writing it.")
            if (!sha(back).contentEquals(sha(data))) throw IOException("$path on the card does not match what was written.")
        }
    }

    data class AfterBoot(val serverPublic: String?, val result: String?)

    /** What the Pi wrote to its boot partition during setup: the WireGuard server public key and a short result note. */
    fun readAfterBoot(dev: BlockDevice): AfterBoot {
        val v = FatVolume.open(dev)
        val pub = v.readFile(SERVER_PUB)?.let { String(it, Charsets.US_ASCII).trim() }?.takeIf { PiServerFiles.validWgKey(it) }
        val res = v.readFile(RESULT)?.takeIf { it.size <= 64 * 1024 }?.let { String(it, Charsets.UTF_8).filter { c -> c == '\n' || c in ' '..'~' } }
        return AfterBoot(pub, res)
    }

    private fun sha(b: ByteArray) = MessageDigest.getInstance("SHA-256").digest(b)
}
