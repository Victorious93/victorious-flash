package com.victorious.flash.android.piserver

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class PiServerPlanTest {
    private val setupSh = File("../../catalog/pi-server/setup.sh").readText()

    @Test fun makesKeysOnThePhoneAndKeepsTheRightHalf() {
        val p = PiServerPlan.make(PiServerForm(devices = "phone laptop,tablet", wifiOn = true, ssid = "Home", wifiPassword = "longenough"), setupSh)
        assertEquals(listOf("user-data", "network-config", "meta-data"), p.files.keys.toList())
        assertEquals(listOf("phone", "laptop", "tablet"), p.server.clients.map { it.first })
        assertEquals(listOf("10.66.0.2", "10.66.0.3", "10.66.0.4"), p.server.clients.map { it.second })
        val userData = String(p.files.getValue("user-data"))
        for ((_, _, priv) in p.server.clients) {
            assertFalse("a device's private key must never go on the card", userData.contains(priv))
            assertTrue(userData.contains(Keys.wgPublic(priv)))
        }
        // Lines 1 and 2 of every Ed25519 key file are the same header; line 4 on holds the secret.
        assertFalse(userData.contains(p.server.sshPrivate.lines()[4]))
        assertTrue(userData.contains(p.server.sshPublic))
        assertTrue(p.server.knownHosts.startsWith("pi-vpn.local ssh-ed25519 "))
        val other = PiServerPlan.make(PiServerForm(), setupSh)
        assertNotEquals(p.server.sshPrivate, other.server.sshPrivate)
    }

    @Test fun savedServerRoundTrips() {
        val p = PiServerPlan.make(PiServerForm(), setupSh)
        val dir = kotlin.io.path.createTempDirectory("srv").toFile()
        try {
            p.server.save(dir)
            assertEquals(p.server, SavedServer.load(dir))
        } finally { dir.deleteRecursively() }
    }

    @Test fun headscaleNeedsItsPackage() {
        val f = PiServerForm(headscaleOn = true, serverUrl = "https://hs.example.com")
        assertTrue(runCatching { PiServerPlan.make(f, setupSh) }.isFailure)
        val p = PiServerPlan.make(f, setupSh, byteArrayOf(1, 2, 3), "b".repeat(64))
        assertEquals(3, p.files.getValue("victorious/headscale.deb").size)
        assertTrue(String(p.files.getValue("user-data")).contains("VF_HS_DEB_SHA256='${"b".repeat(64)}'"))
    }

    @Test fun checksumsFile() {
        val sums = "${"a".repeat(64)}  headscale_0.29.6_linux_amd64.deb\n${"c".repeat(64)}  headscale_0.29.6_linux_arm64.deb\n"
        assertEquals("c".repeat(64), PiServerPlan.shaFromChecksums(sums, "headscale_0.29.6_linux_arm64.deb"))
        assertNull(PiServerPlan.shaFromChecksums(sums, "headscale_0.29.6_linux_arm.deb"))
    }
}
