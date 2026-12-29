package com.victorious.flash.android.piserver

import java.io.File
import java.io.IOException
import java.security.SecureRandom
import java.util.Properties

/** What the user fills in on the phone. Keys are made from this by [PiServerPlan.make]. */
data class PiServerForm(
    val hostname: String = "pi-vpn",
    val username: String = "victor",
    val timezone: String? = null,
    val wifiOn: Boolean = false,
    val ssid: String = "",
    val wifiPassword: String = "",
    val country: String = "US",
    val usbGadget: Boolean = true,
    val wireguardOn: Boolean = true,
    val wgPort: String = "51820",
    /** Comma- or space-separated device names, one WireGuard client each. */
    val devices: String = "phone, laptop",
    val headscaleOn: Boolean = false,
    val serverUrl: String = "",
    val hsPort: String = "8080",
) {
    fun deviceNames() = devices.split(',', ' ', '\n').map { it.trim() }.filter { it.isNotEmpty() }
}

/** One Pi server this phone made a card for. Holds secrets: kept only in the app's no-backup storage. */
data class SavedServer(
    val hostname: String,
    val username: String,
    val wgPort: Int?,
    /** (name, tunnel address, WireGuard private key) for each device. */
    val clients: List<Triple<String, String, String>>,
    /** This phone's SSH key for the Pi (OpenSSH private key text) and the pinned host key line. */
    val sshPrivate: String,
    val sshPublic: String,
    val knownHosts: String,
    val headscaleUrl: String?,
) {
    fun save(dir: File) {
        val p = Properties()
        p["hostname"] = hostname; p["username"] = username
        wgPort?.let { p["wg_port"] = it.toString() }
        headscaleUrl?.let { p["headscale_url"] = it }
        p["clients"] = clients.size.toString()
        clients.forEachIndexed { i, (n, a, k) -> p["client.$i.name"] = n; p["client.$i.addr"] = a; p["client.$i.private"] = k }
        p["ssh_private"] = sshPrivate; p["ssh_public"] = sshPublic; p["known_hosts"] = knownHosts
        dir.mkdirs(); restrict(dir)
        val tmp = File(dir, "server.properties.tmp")
        tmp.outputStream().use { p.store(it, "Victorious Flash Pi server (secret: never share this file)") }
        restrict(tmp)
        if (!tmp.renameTo(File(dir, "server.properties"))) throw IOException("could not save the Pi server keys")
    }

    companion object {
        fun load(dir: File): SavedServer? {
            val f = File(dir, "server.properties"); if (!f.isFile) return null
            val p = Properties(); f.inputStream().use(p::load)
            val n = p.getProperty("clients")?.toIntOrNull() ?: return null
            if (n !in 0..PiServerFiles.MAX_WG_CLIENTS) return null
            return SavedServer(
                hostname = p.getProperty("hostname") ?: return null,
                username = p.getProperty("username") ?: return null,
                wgPort = p.getProperty("wg_port")?.toIntOrNull(),
                clients = (0 until n).map { Triple(p.getProperty("client.$it.name") ?: return null, p.getProperty("client.$it.addr") ?: return null, p.getProperty("client.$it.private") ?: return null) },
                sshPrivate = p.getProperty("ssh_private") ?: return null,
                sshPublic = p.getProperty("ssh_public") ?: return null,
                knownHosts = p.getProperty("known_hosts") ?: return null,
                headscaleUrl = p.getProperty("headscale_url"),
            )
        }

        /** Owner-only, best effort (app storage is already private to the app). */
        fun restrict(f: File) {
            f.setReadable(false, false); f.setWritable(false, false); f.setExecutable(false, false)
            f.setReadable(true, true); f.setWritable(true, true); if (f.isDirectory) f.setExecutable(true, true)
        }
    }
}

/** A prepared card: the boot files to write and the record to keep. */
class CardPlan(val files: LinkedHashMap<String, ByteArray>, val server: SavedServer, val bootFiles: BootFiles)

object PiServerPlan {
    /**
     * Makes every key on this phone and renders the boot files.
     * The WireGuard server key is not made here: the Pi makes it on first boot and leaves only the public half on the card.
     * [headscaleDeb] is the verified package (name, bytes, SHA-256) when Headscale is on.
     */
    fun make(form: PiServerForm, setupSh: String, headscaleDeb: ByteArray? = null, headscaleSha: String? = null, rng: SecureRandom = SecureRandom()): CardPlan {
        fun bad(m: String): Nothing = throw PiServerException(m)
        val wgPort = if (form.wireguardOn) form.wgPort.trim().toIntOrNull() ?: bad("WireGuard needs a port, usually 51820.") else null
        val hsPort = if (form.headscaleOn) form.hsPort.trim().toIntOrNull() ?: bad("Headscale needs a port, usually 8080.") else null
        if (form.headscaleOn && (headscaleDeb == null || headscaleSha == null)) bad("The Headscale package has not been downloaded yet.")
        val host = form.hostname.trim()
        val (hostPriv, hostPub) = Keys.sshKeypair(Keys.random32(rng), "$host host")
        val (sshPriv, sshPub) = Keys.sshKeypair(Keys.random32(rng), "victorious-flash-android@$host")
        val clientKeys = if (form.wireguardOn) form.deviceNames().map { it to Keys.wgKeypair(Keys.random32(rng)) } else emptyList()
        val req = PiServerRequest(
            hostname = host, username = form.username.trim(), sshAuthorizedKey = sshPub, hostKeyPrivate = hostPriv, hostKeyPublic = hostPub,
            timezone = form.timezone?.trim()?.takeIf { it.isNotEmpty() },
            wifi = if (form.wifiOn) Wifi(form.ssid, form.wifiPassword, form.country.trim().uppercase()) else null,
            usbGadget = form.usbGadget,
            wireguard = wgPort?.let { p -> WireGuard(p, clientKeys.map { (n, k) -> WgClient(n, k.second) }) },
            headscale = hsPort?.let { Headscale(form.serverUrl.trim(), it, headscaleSha!!.lowercase()) },
        )
        val instance = ByteArray(8).also(rng::nextBytes).joinToString("") { "%02x".format(it) }
        val boot = PiServerFiles.render(req, instance, setupSh)
        val files = boot.asMap()
        if (headscaleDeb != null && form.headscaleOn) files["victorious/headscale.deb"] = headscaleDeb
        val addrs = boot.wgAddresses.toMap()
        val server = SavedServer(
            hostname = host, username = req.username, wgPort = wgPort,
            clients = clientKeys.map { (n, k) -> Triple(n, addrs.getValue(n), k.first) },
            sshPrivate = sshPriv, sshPublic = sshPub, knownHosts = PiServerFiles.knownHostsLine(host, hostPub),
            headscaleUrl = req.headscale?.serverUrl)
        return CardPlan(files, server, boot)
    }

    /** The line for Headscale's package in its release's checksums.txt, or null. */
    fun shaFromChecksums(checksums: String, file: String): String? = checksums.lineSequence()
        .map { it.trim().split(Regex("\\s+")) }
        .firstOrNull { it.size == 2 && it[1].removePrefix("*") == file && it[0].length == 64 && it[0].all { c -> c in '0'..'9' || c in 'a'..'f' } }?.get(0)
}
