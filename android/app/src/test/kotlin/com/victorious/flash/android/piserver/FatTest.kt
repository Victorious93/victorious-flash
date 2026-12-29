package com.victorious.flash.android.piserver

import com.victorious.flash.android.otg.FileBlockDevice
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.io.File
import java.io.RandomAccessFile
import kotlin.random.Random

/**
 * Builds real FAT16/FAT32 cards with dosfstools, writes the Pi server files with the phone's FAT writer, then has
 * fsck.fat and mtools check them. Skipped where those tools are missing (CI installs them).
 */
class FatTest {
    /** CI sets VF_REQUIRE_FAT_TOOLS=1 so a missing tool fails the build instead of skipping these tests. */
    private fun tool(name: String) = listOf("/usr/sbin/$name", "/sbin/$name", "/usr/bin/$name").firstOrNull { File(it).canExecute() }
        .also { if (it == null && System.getenv("VF_REQUIRE_FAT_TOOLS") == "1") throw AssertionError("$name is required (VF_REQUIRE_FAT_TOOLS=1)") }
    private fun run(vararg cmd: String): Pair<Int, String> {
        val p = ProcessBuilder(*cmd).redirectErrorStream(true).start()
        val out = p.inputStream.bufferedReader().readText()
        return p.waitFor() to out
    }

    private val startLba = 2048L

    /** A disk image with one FAT partition at [startLba] of [mb] MiB, formatted with mkfs.fat. */
    private fun card(dir: File, fatBits: Int, mb: Int, sectorsPerCluster: Int): File {
        val mkfs = tool("mkfs.fat"); assumeTrue("mkfs.fat not installed", mkfs != null)
        val img = File(dir, "card.img")
        val sectors = mb * 2048L
        RandomAccessFile(img, "rw").use { f ->
            f.setLength((startLba + sectors + 2048) * 512)
            val mbr = ByteArray(512)
            val e = 446
            mbr[e + 4] = (if (fatBits == 32) 0x0c else 0x0e).toByte()
            mbr.put32(e + 8, startLba); mbr.put32(e + 12, sectors)
            mbr[510] = 0x55; mbr[511] = 0xAA.toByte()
            f.write(mbr)
        }
        val (code, out) = run(mkfs!!, "-F", "$fatBits", "-s", "$sectorsPerCluster", "-n", "bootfs", "--offset", "$startLba", img.path, "${sectors / 2}")
        assertEquals(out, 0, code)
        return img
    }

    private fun partitionCopy(img: File, dir: File): File {
        val part = File(dir, "part.img")
        RandomAccessFile(img, "r").use { i -> RandomAccessFile(part, "rw").use { o ->
            val p = ByteArray(1 shl 20); i.seek(startLba * 512)
            while (true) { val n = i.read(p); if (n < 0) break; o.write(p, 0, n) }
        } }
        return part
    }

    private fun fsckClean(img: File, dir: File) {
        val fsck = tool("fsck.fat"); assumeTrue(fsck != null)
        val (code, out) = run(fsck!!, "-n", "-v", partitionCopy(img, dir).path)
        assertEquals("fsck.fat found problems:\n$out", 0, code)
        assertEquals("fsck.fat found problems:\n$out", false, out.contains("Free cluster summary wrong") || out.contains("differ"))
    }

    private fun mtype(img: File, path: String): ByteArray {
        val m = tool("mtype"); assumeTrue("mtools not installed", m != null)
        val p = ProcessBuilder(m!!, "-i", "${img.path}@@${startLba * 512}", "::$path").start()
        val bytes = p.inputStream.readBytes(); assertEquals(0, p.waitFor())
        return bytes
    }

    private fun mcopyIn(img: File, local: File, path: String) {
        val m = tool("mcopy"); assumeTrue(m != null)
        assertEquals(0, run(m!!, "-i", "${img.path}@@${startLba * 512}", local.path, "::$path").first)
    }

    private fun files(): Map<String, ByteArray> = linkedMapOf(
        "user-data" to "#cloud-config\nhostname: \"pi\"\n".repeat(400).toByteArray(),
        "network-config" to "network:\n  version: 2\n".toByteArray(),
        "meta-data" to "instance-id: \"victorious-0123456789abcdef\"\n".toByteArray(),
        "victorious/headscale.deb" to Random(7).nextBytes(300_000))

    private fun roundTrip(fatBits: Int, mb: Int, spc: Int) {
        val dir = kotlin.io.path.createTempDirectory("fat").toFile()
        try {
            val img = card(dir, fatBits, mb, spc)
            // Raspberry Pi OS ships its own user-data; it must be replaced, not duplicated.
            File(dir, "user-data").writeText("#cloud-config\n# stock file from the image\n".repeat(50))
            mcopyIn(img, File(dir, "user-data"), "user-data")
            File(dir, "cmdline.txt").writeText("console=serial0 root=PARTUUID=1234-02 rootwait\n")
            mcopyIn(img, File(dir, "cmdline.txt"), "cmdline.txt")

            FileBlockDevice(img, 512, img.length() / 512).use { dev ->
                val v = FatVolume.open(dev)
                assertEquals(fatBits == 32, v.fat32)
                BootCard.inject(dev, files())
                assertNull(BootCard.readAfterBoot(dev).serverPublic)
            }
            fsckClean(img, dir)
            for ((path, data) in files()) assertArrayEquals(path, data, mtype(img, path))
            assertEquals("console=serial0 root=PARTUUID=1234-02 rootwait\n", String(mtype(img, "cmdline.txt")))
            val listing = run(tool("mdir")!!, "-i", "${img.path}@@${startLba * 512}", "-b", "::").second
            assertEquals(listing, 1, listing.lines().count { it.endsWith("/user-data") })

            // Write again (a second card from the same image is the same as replacing every file).
            FileBlockDevice(img, 512, img.length() / 512).use { dev -> BootCard.inject(dev, files()) }
            fsckClean(img, dir)
            for ((path, data) in files()) assertArrayEquals(path, data, mtype(img, path))
        } finally { dir.deleteRecursively() }
    }

    @Test fun fat32WithSmallClusters() = roundTrip(32, 40, 1)
    /** Raspberry Pi OS's bootfs: 512 MiB, made by pi-gen with mkdosfs -F 32 -s 4. */
    @Test fun fat32LikeRaspberryPiOs() = roundTrip(32, 512, 4)
    /** mkfs.fat -F 32 can make a FAT32 with fewer than 65525 clusters. */
    @Test fun smallForcedFat32() = roundTrip(32, 64, 8)
    @Test fun fat16() = roundTrip(16, 32, 4)

    @Test fun rootFolderGrowsWhenFull() {
        val dir = kotlin.io.path.createTempDirectory("fat").toFile()
        try {
            val img = card(dir, 32, 40, 1) // 512-byte clusters: 16 slots per root cluster
            val names = (1..20).map { "file-number-$it.txt" }
            FileBlockDevice(img, 512, img.length() / 512).use { dev ->
                val v = FatVolume.open(dev)
                names.forEach { v.writeFile(it, it.toByteArray()) }
                v.flush()
            }
            fsckClean(img, dir)
            names.forEach { assertEquals(it, String(mtype(img, it))) }
        } finally { dir.deleteRecursively() }
    }

    @Test fun readsWhatThePiLeaves() {
        val dir = kotlin.io.path.createTempDirectory("fat").toFile()
        try {
            val img = card(dir, 32, 40, 1)
            val (_, pub) = Keys.wgKeypair(ByteArray(32) { 5 })
            File(dir, BootCard.SERVER_PUB).writeText("$pub\n"); mcopyIn(img, File(dir, BootCard.SERVER_PUB), BootCard.SERVER_PUB)
            File(dir, BootCard.RESULT).writeText("wireguard ok\n"); mcopyIn(img, File(dir, BootCard.RESULT), BootCard.RESULT)
            FileBlockDevice(img, 512, img.length() / 512).use { dev ->
                val a = BootCard.readAfterBoot(dev)
                assertEquals(pub, a.serverPublic)
                assertEquals("wireguard ok\n", a.result)
            }
        } finally { dir.deleteRecursively() }
    }

    @Test(expected = IllegalArgumentException::class) fun onlyAllowedFiles() {
        BootCard.inject(com.victorious.flash.android.otg.MemBlockDevice(512, 64), mapOf("config.txt" to ByteArray(1)))
    }
}
