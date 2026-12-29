package com.victorious.flash.android.piserver

import com.victorious.flash.android.otg.DiskWriter
import com.victorious.flash.android.otg.FileBlockDevice
import com.victorious.flash.android.otg.XzImage
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.io.File
import java.io.RandomAccessFile

/**
 * The whole phone flow on the real Raspberry Pi OS Lite image: unpack-and-write with read-back, add the Pi server
 * files, then check them with fsck.fat and mtools. Runs only when CI downloads the image
 * (VF_PI_IMAGE_XZ = path, VF_PI_IMAGE_SHA = its pinned SHA-256).
 */
class RealPiImageTest {
    @Test fun writesARealPiServerCard() {
        val xz = System.getenv("VF_PI_IMAGE_XZ")?.let(::File); val sha = System.getenv("VF_PI_IMAGE_SHA")
        assumeTrue("VF_PI_IMAGE_XZ not set", xz != null && xz.isFile && sha != null)
        val size = XzImage.uncompressedSize(xz!!)
        val card = File.createTempFile("pi-card", ".img")
        try {
            val blocks = (size + (64L shl 20)) / 512
            FileBlockDevice(card, 512, blocks).use { dev ->
                val r = DiskWriter(dev).runXz({ xz.inputStream() }, xz.length(), size, sha!!)
                assertTrue(r.toString(), r is DiskWriter.Result.Verified)
                val p = Mbr.firstFat(dev)
                val report = StringBuilder()
                report.append("boot partition: #${p.index} type 0x%02x at LBA ${p.startLba}, ${p.sectors} sectors, FAT32 ${FatVolume.open(dev).fat32}\n".format(p.type))
                report.append("files already on the boot partition: " + FatVolume.open(dev).list().joinToString { it.name } + "\n")
                val plan = PiServerPlan.make(PiServerForm(wifiOn = true, ssid = "Home", wifiPassword = "longenough", headscaleOn = true, serverUrl = "https://hs.example.com"),
                    File("../../catalog/pi-server/setup.sh").readText(), ByteArray(5_000_000) { (it % 251).toByte() }, "d".repeat(64))
                BootCard.inject(dev, plan.files)
                val offset = p.startLba * 512
                // Second reader: mtools must see the same bytes.
                for ((path, data) in plan.files) {
                    val proc = ProcessBuilder("mtype", "-i", "${card.path}@@$offset", "::$path").start()
                    assertArrayEquals(path, data, proc.inputStream.readBytes()); assertEquals(0, proc.waitFor())
                }
                // And fsck.fat must find nothing wrong.
                val part = File.createTempFile("bootfs", ".img")
                try {
                    RandomAccessFile(card, "r").use { i -> RandomAccessFile(part, "rw").use { o ->
                        i.seek(offset); val b = ByteArray(1 shl 20); var left = p.sectors * 512
                        while (left > 0) { val n = i.read(b, 0, minOf(b.size.toLong(), left).toInt()); if (n < 0) break; o.write(b, 0, n); left -= n }
                    } }
                    val f = ProcessBuilder("fsck.fat", "-n", part.path).redirectErrorStream(true).start()
                    val out = f.inputStream.bufferedReader().readText()
                    assertEquals(out, 0, f.waitFor())
                    report.append("written and read back: ${plan.files.keys.joinToString()}\nfsck.fat -n:\n$out")
                    System.getenv("VF_PI_REPORT")?.let { File(it).writeText(report.toString()) }
                } finally { part.delete() }
            }
        } finally { card.delete() }
    }
}
