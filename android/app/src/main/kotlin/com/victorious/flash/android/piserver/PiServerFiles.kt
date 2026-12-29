package com.victorious.flash.android.piserver

/*
 * The phone's copy of the desktop card renderer (crates/flash-core/src/piserver.rs).
 * Output must be byte-for-byte the same as the Rust code: PiServerFilesTest checks both against
 * crates/flash-core/tests/golden-pi-server/. Change the two together, then regenerate the goldens.
 */

class PiServerException(message: String) : Exception(message)

data class Wifi(val ssid: String, val password: String, val country: String)
data class WgClient(val name: String, val publicKey: String)
data class WireGuard(val port: Int, val clients: List<WgClient>)
data class Headscale(val serverUrl: String, val port: Int, val debSha256: String)

data class PiServerRequest(
    val hostname: String,
    val username: String,
    /** This phone's SSH public key for the Pi (`ssh-ed25519 AAAA...`). */
    val sshAuthorizedKey: String,
    /** The Pi's SSH host key pair, made on the phone so it can be pinned. */
    val hostKeyPrivate: String,
    val hostKeyPublic: String,
    val timezone: String? = null,
    val wifi: Wifi? = null,
    val usbGadget: Boolean = false,
    val wireguard: WireGuard? = null,
    val headscale: Headscale? = null,
)

data class BootFiles(val userData: String, val networkConfig: String?, val metaData: String, val wgAddresses: List<Pair<String, String>>) {
    /** Boot-partition path to contents, in the order they are written. */
    fun asMap(): LinkedHashMap<String, ByteArray> = linkedMapOf<String, ByteArray>().apply {
        put("user-data", userData.toByteArray())
        networkConfig?.let { put("network-config", it.toByteArray()) }
        put("meta-data", metaData.toByteArray())
    }
}

object PiServerFiles {
    const val WG_SUBNET = "10.66.0.0/24"
    const val WG_SERVER_ADDR = "10.66.0.1"
    const val MAX_WG_CLIENTS = 50
    const val HEADSCALE_VERSION = "0.29.6"
    fun headscaleDebName() = "headscale_${HEADSCALE_VERSION}_linux_arm64.deb"
    fun headscaleReleaseBase() = "https://github.com/juanfont/headscale/releases/download/v$HEADSCALE_VERSION"

    private val RESERVED_USERS = setOf("root", "daemon", "bin", "sys", "sync", "nobody", "systemd-network", "messagebus", "sshd", "headscale")
    private fun lowerDigit(c: Char) = c in 'a'..'z' || c in '0'..'9'

    fun validHostname(s: String) = s.isNotEmpty() && s.length <= 63 && !s.startsWith('-') && !s.endsWith('-') && s.all { lowerDigit(it) || it == '-' }

    fun validUsername(s: String) = s.isNotEmpty() && (s[0] in 'a'..'z' || s[0] == '_') && s.length <= 32 &&
        s.all { lowerDigit(it) || it == '_' || it == '-' } && s !in RESERVED_USERS

    private fun validLabel(s: String) = s.isNotEmpty() && s.length <= 32 && s.all { it.isAsciiAlnum() || it == '-' || it == '_' }

    fun validWgKey(s: String): Boolean {
        if (s.length != 44) return false
        return runCatching { java.util.Base64.getDecoder().decode(s).size == 32 }.getOrDefault(false)
    }

    private fun validSshEd25519Public(s: String): Boolean {
        if (s.contains('\n')) return false
        val p = s.split(' ')
        if (p.size < 2 || p[0] != "ssh-ed25519") return false
        if (p[1].isEmpty() || !p[1].all { it.isAsciiAlnum() || it in "+/=" }) return false
        return p.drop(2).all { part -> part.all { it in '!'..'~' } }
    }

    private fun validPrivateKeyBlock(s: String) = s.startsWith("-----BEGIN OPENSSH PRIVATE KEY-----\n") &&
        s.trimEnd().endsWith("-----END OPENSSH PRIVATE KEY-----") && s.all { it.isAsciiAlnum() || it in "+/=-\n " }

    private fun validTimezone(s: String) = s.isNotEmpty() && s.length <= 64 && !s.contains("..") && !s.startsWith('/') &&
        s.all { it.isAsciiAlnum() || it in "/_-+" }

    /** `https://host[:port]` (any host) or `http://` only for a `.local`/`.lan` name or a private IPv4 address. */
    fun validServerUrl(s: String): Boolean {
        val i = s.indexOf("://"); if (i < 0) return false
        val scheme = s.substring(0, i); val rest = s.substring(i + 3)
        if (rest.isEmpty() || rest.length > 253 || rest.any { it in "/@?#" }) return false
        val colon = rest.lastIndexOf(':')
        val host = if (colon >= 0) {
            val port = rest.substring(colon + 1)
            val n = if (port.isNotEmpty() && port.all { it in '0'..'9' } && port.length <= 5) port.toInt() else -1
            if (n !in 1..65535) return false
            rest.substring(0, colon)
        } else rest
        if (host.isEmpty() || !host.all { it.isAsciiAlnum() || it == '-' || it == '.' }) return false
        return when (scheme) {
            "https" -> true
            "http" -> privateOrLoopbackV4(host) || host.endsWith(".local") || host.endsWith(".lan")
            else -> false
        }
    }

    /** Same test as Rust's `Ipv4Addr::is_private() || is_loopback()` on a strict dotted quad. */
    private fun privateOrLoopbackV4(h: String): Boolean {
        val p = h.split('.')
        if (p.size != 4) return false
        val o = p.map { part ->
            if (part.isEmpty() || part.length > 3 || !part.all { it in '0'..'9' } || (part.length > 1 && part[0] == '0')) return false
            part.toInt().also { if (it > 255) return false }
        }
        return o[0] == 10 || (o[0] == 172 && o[1] in 16..31) || (o[0] == 192 && o[1] == 168) || o[0] == 127
    }

    private fun countryOk(s: String) = s.length == 2 && s.all { it in 'A'..'Z' }
    private fun Char.isAsciiAlnum() = this in 'a'..'z' || this in 'A'..'Z' || this in '0'..'9'
    private fun utf8Len(s: String) = s.toByteArray(Charsets.UTF_8).size

    private fun bad(m: String): Nothing = throw PiServerException(m)

    fun validate(r: PiServerRequest) {
        if (!validHostname(r.hostname)) bad("Pick a name for the Pi: lowercase letters, digits and dashes, up to 63.")
        if (!validUsername(r.username)) bad("Pick a user name: lowercase letters, digits, _ or -, starting with a letter, not a system name.")
        if (!validSshEd25519Public(r.sshAuthorizedKey)) bad("The phone's SSH key must be an ssh-ed25519 public key.")
        if (!validSshEd25519Public(r.hostKeyPublic) || !validPrivateKeyBlock(r.hostKeyPrivate)) bad("The Pi's SSH host key is not valid.")
        r.timezone?.let { if (!validTimezone(it)) bad("Time zone must look like America/New_York.") }
        r.wifi?.let { w ->
            if (w.ssid.isEmpty() || utf8Len(w.ssid) > 32 || w.ssid.any { it.isISOControl() }) bad("The Wi-Fi name must be 1 to 32 bytes.")
            if (w.password.length < 8 || w.password.length > 63 || !w.password.all { it in ' '..'~' }) bad("The Wi-Fi password must be 8 to 63 plain characters.")
            if (!countryOk(w.country)) bad("The Wi-Fi country must be a two-letter code such as US.")
        }
        if (r.wireguard == null && r.headscale == null) bad("Pick WireGuard, Headscale or both.")
        r.wireguard?.let { wg ->
            if (wg.port !in 1..65535) bad("WireGuard needs a port, usually 51820.")
            if (wg.clients.isEmpty() || wg.clients.size > MAX_WG_CLIENTS) bad("WireGuard needs 1 to $MAX_WG_CLIENTS devices.")
            val seen = HashSet<String>()
            for (c in wg.clients) {
                if (!validLabel(c.name)) bad("Device names: letters, digits, - or _, up to 32.")
                if (!seen.add(c.name)) bad("Device name ${c.name} is used twice.")
                if (!validWgKey(c.publicKey)) bad("The key for ${c.name} is not a WireGuard public key.")
            }
        }
        r.headscale?.let { hs ->
            if (!validServerUrl(hs.serverUrl)) bad("The Headscale address must be https://your.domain, or http:// with a .local name or a home-network IP.")
            if (hs.port !in 1..65535) bad("Headscale needs a port, usually 8080.")
            if (!(hs.debSha256.length == 64 && hs.debSha256.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' })) bad("The Headscale package checksum is missing.")
            if (r.wireguard?.port == hs.port) bad("WireGuard and Headscale need different ports.")
        }
    }

    /** JSON string quoting exactly as serde_json writes it (also a valid YAML double-quoted scalar). */
    fun jsonQuote(s: String): String {
        val b = StringBuilder(s.length + 2).append('"')
        for (c in s) {
            when (c) {
                '"' -> b.append("\\\"")
                '\\' -> b.append("\\\\")
                '\n' -> b.append("\\n")
                '\r' -> b.append("\\r")
                '\t' -> b.append("\\t")
                '\u0008' -> b.append("\\b")
                '\u000c' -> b.append("\\f")
                else -> if (c < ' ') b.append("\\u00").append("%02x".format(c.code)) else b.append(c)
            }
        }
        return b.append('"').toString()
    }

    private fun envLine(k: String, v: String) = "$k='${v.replace("'", "")}'\n"

    private fun setupEnv(r: PiServerRequest, addrs: List<Pair<String, String>>): String {
        val e = StringBuilder("# Written by Victorious Flash. Read by /usr/local/sbin/victorious-pi-setup.\n")
        e.append(envLine("VF_WIREGUARD", if (r.wireguard != null) "1" else "0"))
        e.append(envLine("VF_HEADSCALE", if (r.headscale != null) "1" else "0"))
        r.wireguard?.let { wg ->
            e.append(envLine("VF_WG_PORT", wg.port.toString()))
            e.append(envLine("VF_WG_SUBNET", WG_SUBNET))
            e.append(envLine("VF_WG_SERVER_ADDR", WG_SERVER_ADDR))
            val peers = wg.clients.zip(addrs).joinToString(" ") { (c, a) -> "${c.name},${c.publicKey},${a.second}" }
            e.append(envLine("VF_WG_PEERS", peers))
        }
        r.headscale?.let { hs ->
            e.append(envLine("VF_HS_SERVER_URL", hs.serverUrl))
            e.append(envLine("VF_HS_PORT", hs.port.toString()))
            e.append(envLine("VF_HS_DEB_SHA256", hs.debSha256.lowercase()))
        }
        return e.toString()
    }

    /** Render the boot files. [instanceId] must be fresh per card (16+ hex characters). [setupSh] is catalog/pi-server/setup.sh. */
    fun render(r: PiServerRequest, instanceId: String, setupSh: String): BootFiles {
        validate(r)
        if (instanceId.length < 16 || !instanceId.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' }) bad("bad instance id")
        val addrs = r.wireguard?.clients?.mapIndexed { i, c -> c.name to "10.66.0.${i + 2}" } ?: emptyList()
        val q = ::jsonQuote
        val u = StringBuilder("#cloud-config\n# Written by Victorious Flash (Pi server card). Wiped by the Pi after first boot.\n")
        u.append("hostname: ${q(r.hostname)}\nmanage_etc_hosts: true\n")
        r.timezone?.let { u.append("timezone: ${q(it)}\n") }
        u.append("users:\n  - name: ${q(r.username)}\n    groups: [users, adm, sudo, netdev]\n    shell: /bin/bash\n    lock_passwd: true\n    sudo: \"ALL=(ALL) NOPASSWD:ALL\"\n    ssh_authorized_keys:\n      - ${q(r.sshAuthorizedKey)}\n")
        u.append("disable_root: true\nssh_pwauth: false\n# Raspberry Pi OS extension: turn on the SSH server (setup.sh also enables it).\nenable_ssh: true\nssh_deletekeys: true\n")
        u.append("ssh_keys:\n  ed25519_private: ${q(r.hostKeyPrivate)}\n  ed25519_public: ${q(r.hostKeyPublic)}\n")
        if (r.usbGadget) u.append("rpi:\n  enable_usb_gadget: true\n")
        u.append("write_files:\n  - path: /usr/local/sbin/victorious-pi-setup\n    permissions: \"0755\"\n    owner: root:root\n    content: ${q(setupSh)}\n")
        u.append("  - path: /etc/victorious-pi/setup.env\n    permissions: \"0600\"\n    owner: root:root\n    content: ${q(setupEnv(r, addrs))}\n")
        u.append("runcmd:\n  - [/usr/local/sbin/victorious-pi-setup]\n")

        val net = r.wifi?.let { w ->
            "network:\n  version: 2\n  wifis:\n    renderer: NetworkManager\n    wlan0:\n      dhcp4: true\n      optional: true\n      regulatory-domain: ${q(w.country)}\n      access-points:\n        ${q(w.ssid)}:\n          password: ${q(w.password)}\n"
        }
        val meta = "instance-id: ${q("victorious-$instanceId")}\nlocal-hostname: ${q(r.hostname)}\n"
        return BootFiles(u.toString(), net, meta, addrs)
    }

    /** A WireGuard client config (full tunnel). [endpoint] is how the device reaches the Pi. */
    fun wgClientConfig(clientPrivate: String, clientAddr: String, serverPublic: String, endpoint: String): String {
        if (!validWgKey(clientPrivate) || !validWgKey(serverPublic)) bad("bad WireGuard key")
        if (!privateOrAnyV4(clientAddr)) bad("bad tunnel address")
        if (endpoint.isEmpty() || endpoint.length > 260 || !endpoint.all { it.isAsciiAlnum() || it in ".-:[]" }) bad("bad endpoint")
        return "[Interface]\nPrivateKey = $clientPrivate\nAddress = $clientAddr/32\n\n[Peer]\nPublicKey = $serverPublic\nAllowedIPs = 0.0.0.0/0\nEndpoint = $endpoint\nPersistentKeepalive = 25\n"
    }

    private fun privateOrAnyV4(h: String): Boolean {
        val p = h.split('.')
        return p.size == 4 && p.all { it.isNotEmpty() && it.length <= 3 && it.all { c -> c in '0'..'9' } && (it.length == 1 || it[0] != '0') && it.toInt() <= 255 }
    }

    /** The line for a `known_hosts` file that pins this Pi's host key. */
    fun knownHostsLine(hostname: String, hostKeyPublic: String) = "$hostname.local ${hostKeyPublic.split(' ').take(2).joinToString(" ")}\n"
}
