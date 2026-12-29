package com.victorious.flash.android.piserver

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** The phone must write exactly what the desktop writes. The goldens come from crates/flash-core (golden_files_match). */
class PiServerFilesTest {
    private val golden = File("../../crates/flash-core/tests/golden-pi-server")
    private val setupSh = File("../../catalog/pi-server/setup.sh").readText()
    private val requestJson = File(golden, "request.json").readText()

    /** A top-level or nested string field of request.json (the file is serde_json's pretty output, so one key per line). */
    private fun field(name: String): String {
        val m = Regex("\"" + Regex.escape(name) + "\": \"((?:[^\"\\\\]|\\\\.)*)\"").find(requestJson) ?: error("no $name in request.json")
        return m.groupValues[1].replace("\\n", "\n").replace("\\\"", "\"").replace("\\\\", "\\")
    }

    private fun seed(b: Int) = ByteArray(32) { b.toByte() }

    private fun req(): PiServerRequest {
        val (hpriv, hpub) = Keys.sshKeypair(seed(1), "pi-vpn host")
        val (_, upub) = Keys.sshKeypair(seed(2), "victorious-flash")
        val (_, c1) = Keys.wgKeypair(seed(3))
        val (_, c2) = Keys.wgKeypair(seed(4))
        return PiServerRequest(
            hostname = "pi-vpn", username = "victor", sshAuthorizedKey = upub, hostKeyPrivate = hpriv, hostKeyPublic = hpub,
            timezone = "America/New_York", wifi = Wifi("Home \"Net\": #1", "pa'ss: \"word\" #x", "US"), usbGadget = true,
            wireguard = WireGuard(51820, listOf(WgClient("phone", c1), WgClient("laptop", c2))),
            headscale = Headscale("https://hs.example.com", 8080, "a".repeat(64)))
    }

    @Test fun keysMatchTheDesktop() {
        val (priv, pub) = Keys.wgKeypair(seed(3))
        assertEquals(field("wg_private"), priv)
        assertEquals(field("wg_public"), pub)
        assertEquals(pub, Keys.wgPublic(priv))
        assertEquals(field("ssh_public"), Keys.sshKeypair(seed(2), field("ssh_comment")).second)
        val r = req()
        assertEquals(field("host_key_private"), r.hostKeyPrivate)
        assertEquals(field("host_key_public"), r.hostKeyPublic)
        assertEquals(field("ssh_authorized_key"), r.sshAuthorizedKey)
    }

    @Test fun bootFilesMatchTheDesktopByteForByte() {
        val f = PiServerFiles.render(req(), field("instance_id"), setupSh)
        assertEquals(File(golden, "user-data").readText(), f.userData)
        assertEquals(File(golden, "network-config").readText(), f.networkConfig)
        assertEquals(File(golden, "meta-data").readText(), f.metaData)
        assertEquals(listOf("phone" to "10.66.0.2", "laptop" to "10.66.0.3"), f.wgAddresses)
    }

    @Test fun clientConfigMatchesTheDesktop() {
        val (priv, _) = Keys.wgKeypair(seed(3))
        val c = PiServerFiles.wgClientConfig(priv, "10.66.0.2", field("client_config_server_public"), "vpn.example.com:51820")
        assertEquals(field("client_config"), c)
    }

    @Test fun jsonQuotingMatchesSerdeJson() {
        assertEquals("\"a\\\"b\\\\c\\n\\r\\t\\b\\f\\u0001\\u001f/é\u007f\"", PiServerFiles.jsonQuote("a\"b\\c\n\r\t\u0008\u000c\u0001\u001f/é\u007f"))
    }

    @Test fun rejectsBadRequests() {
        fun bad(r: PiServerRequest) = runCatching { PiServerFiles.validate(r) }.isFailure
        val r = req()
        assertTrue(bad(r.copy(hostname = "Pi")))
        assertTrue(bad(r.copy(username = "root")))
        assertTrue(bad(r.copy(wireguard = null, headscale = null)))
        assertTrue(bad(r.copy(wifi = Wifi("x", "short", "US"))))
        assertTrue(bad(r.copy(wifi = Wifi("x", "longenough", "us"))))
        assertTrue(bad(r.copy(wireguard = WireGuard(8080, r.wireguard!!.clients))))
        assertTrue(bad(r.copy(wireguard = WireGuard(51820, r.wireguard!!.clients + r.wireguard!!.clients.first()))))
        assertTrue(bad(r.copy(headscale = Headscale("http://hs.example.com", 8080, "a".repeat(64)))))
        assertTrue(bad(r.copy(hostKeyPrivate = "nope")))
        assertTrue(bad(r.copy(timezone = "../etc")))
        assertFalse(bad(r.copy(headscale = Headscale("http://192.168.1.5:8080", 8080, "a".repeat(64)))))
        assertFalse(bad(r.copy(headscale = Headscale("http://pi-vpn.local:8080", 8080, "a".repeat(64)))))
        assertTrue(bad(r.copy(headscale = Headscale("http://8.8.8.8", 8080, "a".repeat(64)))))
    }

    @Test fun knownHostsPinsHostKey() {
        assertEquals("pi-vpn.local ssh-ed25519 AAAA\n", PiServerFiles.knownHostsLine("pi-vpn", "ssh-ed25519 AAAA pi-vpn host"))
    }
}
