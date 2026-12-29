package com.victorious.flash.android.piserver

import com.victorious.flash.android.otg.DiskWriter
import com.victorious.flash.android.otg.MemBlockDevice
import com.victorious.flash.android.otg.XzImage
import com.victorious.flash.android.otg.hex
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.tukaani.xz.LZMA2Options
import org.tukaani.xz.XZOutputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.security.MessageDigest
import kotlin.random.Random

class XzWriteTest {
    private val raw = ByteArray(3 * 1024 * 1024 + 123).also { Random(1).nextBytes(it, 0, 1_000_000) }
    private val xz = ByteArrayOutputStream().also { o -> XZOutputStream(o, LZMA2Options(1)).use { it.write(raw) } }.toByteArray()
    private fun sha(b: ByteArray) = MessageDigest.getInstance("SHA-256").digest(b).hex()

    @Test fun writesTheDecompressedImageAndVerifies() {
        val dev = MemBlockDevice(512, 8192)
        val r = DiskWriter(dev).runXz({ xz.inputStream() }, xz.size.toLong(), raw.size.toLong(), sha(xz))
        assertTrue(r.toString(), r is DiskWriter.Result.Verified)
        assertEquals(sha(raw), (r as DiskWriter.Result.Verified).sha256)
        assertEquals(sha(raw), sha(dev.data.copyOfRange(0, raw.size)))
    }

    /** A real file stream, which (unlike a byte array) fails if read after closing. */
    @Test fun worksFromAFile() {
        val f = File.createTempFile("img", ".img.xz"); f.writeBytes(xz)
        try {
            val r = DiskWriter(MemBlockDevice(512, 8192)).runXz({ f.inputStream() }, f.length(), XzImage.uncompressedSize(f), sha(xz))
            assertTrue(r.toString(), r is DiskWriter.Result.Verified)
        } finally { f.delete() }
    }

    @Test fun wrongVendorHashWritesNothing() {
        val dev = MemBlockDevice(512, 8192)
        val r = DiskWriter(dev).runXz({ xz.inputStream() }, xz.size.toLong(), raw.size.toLong(), "0".repeat(64))
        assertTrue(r is DiskWriter.Result.SourceMismatch)
        assertTrue(dev.writes.isEmpty())
    }

    @Test fun sizeFromTheIndex() {
        val f = File.createTempFile("img", ".img.xz"); f.writeBytes(xz)
        try { assertEquals(raw.size.toLong(), XzImage.uncompressedSize(f)) } finally { f.delete() }
        assertTrue(XzImage.isXz("2025-11-24-raspios-trixie-arm64-lite.img.xz"))
    }

    @Test fun lyingSizeIsCaught() {
        val dev = MemBlockDevice(512, 8192)
        val r = runCatching { DiskWriter(dev).runXz({ xz.inputStream() }, xz.size.toLong(), raw.size.toLong() - 1000, sha(xz)) }
        assertTrue(r.isFailure)
    }

    @Test fun tooSmallCard() {
        val r = DiskWriter(MemBlockDevice(512, 100)).runXz({ xz.inputStream() }, xz.size.toLong(), raw.size.toLong(), sha(xz))
        assertTrue(r is DiskWriter.Result.TooSmall)
    }
}
