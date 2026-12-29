package com.victorious.flash.android.piserver

import com.victorious.flash.android.otg.BlockDevice
import java.io.IOException

/** Byte-addressed view of part of a block device. Writes that don't cover whole blocks read, patch and rewrite the block. */
class ByteWindow(private val dev: BlockDevice, private val base: Long, val length: Long) {
    private val bs = dev.blockSize

    init { require(base >= 0 && length > 0 && base % bs == 0L && base + length <= dev.bytes) { "window outside the device" } }

    fun read(pos: Long, buf: ByteArray, off: Int = 0, len: Int = buf.size - off) {
        check(pos, len)
        var p = base + pos; var o = off; var left = len
        val blk = ByteArray(bs)
        while (left > 0) {
            val lba = p / bs; val inBlk = (p % bs).toInt()
            if (inBlk == 0 && left >= bs) {
                val n = minOf(left / bs, 128)
                dev.read(lba, n, buf, o)
                p += n.toLong() * bs; o += n * bs; left -= n * bs
            } else {
                dev.read(lba, 1, blk, 0)
                val n = minOf(bs - inBlk, left)
                System.arraycopy(blk, inBlk, buf, o, n)
                p += n; o += n; left -= n
            }
        }
    }

    fun write(pos: Long, buf: ByteArray, off: Int = 0, len: Int = buf.size - off) {
        check(pos, len)
        var p = base + pos; var o = off; var left = len
        val blk = ByteArray(bs)
        while (left > 0) {
            val lba = p / bs; val inBlk = (p % bs).toInt()
            if (inBlk == 0 && left >= bs) {
                val n = minOf(left / bs, 128)
                val tmp = ByteArray(n * bs); System.arraycopy(buf, o, tmp, 0, n * bs)
                dev.write(lba, n, tmp, 0)
                p += n.toLong() * bs; o += n * bs; left -= n * bs
            } else {
                dev.read(lba, 1, blk, 0)
                val n = minOf(bs - inBlk, left)
                System.arraycopy(buf, o, blk, inBlk, n)
                dev.write(lba, 1, blk, 0)
                p += n; o += n; left -= n
            }
        }
    }

    fun read(pos: Long, len: Int) = ByteArray(len).also { read(pos, it) }

    private fun check(pos: Long, len: Int) { if (pos < 0 || len < 0 || pos + len > length) throw IOException("read or write outside the partition") }
}

internal fun ByteArray.u16(i: Int) = (this[i].toInt() and 0xff) or ((this[i + 1].toInt() and 0xff) shl 8)
internal fun ByteArray.u32(i: Int) = (u16(i).toLong() or (u16(i + 2).toLong() shl 16))
internal fun ByteArray.put16(i: Int, v: Int) { this[i] = v.toByte(); this[i + 1] = (v ushr 8).toByte() }
internal fun ByteArray.put32(i: Int, v: Long) { put16(i, (v and 0xffff).toInt()); put16(i + 2, ((v ushr 16) and 0xffff).toInt()) }

object Mbr {
    data class Partition(val index: Int, val type: Int, val startLba: Long, val sectors: Long)
    private val FAT_TYPES = setOf(0x06, 0x0b, 0x0c, 0x0e)

    /** The partition table of a DOS/MBR disk (Raspberry Pi OS images use one). Sectors here are 512 bytes. */
    fun partitions(dev: BlockDevice): List<Partition> {
        val s = ByteWindow(dev, 0, minOf(dev.bytes, 4096L)).read(0, 512)
        if (s[510] != 0x55.toByte() || s[511] != 0xAA.toByte()) throw IOException("The card has no partition table.")
        return (0 until 4).mapNotNull { i ->
            val e = 446 + i * 16
            val type = s[e + 4].toInt() and 0xff
            val start = s.u32(e + 8); val count = s.u32(e + 12)
            if (type == 0 || count == 0L) null else Partition(i + 1, type, start, count)
        }
    }

    /** The first FAT partition: the Raspberry Pi boot partition. */
    fun firstFat(dev: BlockDevice): Partition = partitions(dev).firstOrNull { it.type in FAT_TYPES }
        ?: throw IOException("The card has no FAT boot partition.")
}

/**
 * A small FAT16/FAT32 writer: enough to replace a few files in the root of a boot partition and in one folder under it.
 * Long file names are written (cloud-init needs `user-data`, `network-config`, `meta-data`). Not a general file system.
 */
class FatVolume private constructor(private val w: ByteWindow) {
    val bytesPerSector: Int; val sectorsPerCluster: Int; private val reserved: Int; private val fats: Int
    private val rootEntries: Int; private val sectorsPerFat: Long; private val totalSectors: Long
    val fat32: Boolean; private val rootCluster: Long; private val fsInfoSector: Int
    private val firstDataSector: Long; private val clusterCount: Long
    val clusterBytes: Int
    private val fat: ByteArray
    private val dirtyFat = java.util.BitSet()

    init {
        val b = w.read(0, 512)
        if (b[510] != 0x55.toByte() || b[511] != 0xAA.toByte()) throw IOException("The boot partition is not a FAT file system.")
        bytesPerSector = b.u16(11); sectorsPerCluster = b[13].toInt() and 0xff
        reserved = b.u16(14); fats = b[16].toInt() and 0xff; rootEntries = b.u16(17)
        val tot16 = b.u16(19); val fat16sz = b.u16(22)
        totalSectors = if (tot16 != 0) tot16.toLong() else b.u32(32)
        sectorsPerFat = if (fat16sz != 0) fat16sz.toLong() else b.u32(36)
        if (bytesPerSector !in listOf(512, 1024, 2048, 4096) || sectorsPerCluster == 0 || sectorsPerCluster and (sectorsPerCluster - 1) != 0 ||
            reserved == 0 || fats !in 1..2 || sectorsPerFat == 0L || totalSectors == 0L) throw IOException("The boot partition's FAT header is not valid.")
        if (totalSectors * bytesPerSector > w.length) throw IOException("The FAT file system is larger than its partition.")
        val rootSectors = ((rootEntries * 32) + bytesPerSector - 1) / bytesPerSector
        firstDataSector = reserved + fats * sectorsPerFat + rootSectors
        clusterCount = (totalSectors - firstDataSector) / sectorsPerCluster
        // Like Linux and dosfstools, go by the header: FAT32 has no 16-bit FAT size. A FAT32 made with mkfs.fat -F 32
        // can have fewer than 65525 clusters.
        fat32 = fat16sz == 0
        if (!fat32 && clusterCount < 4085) throw IOException("FAT12 is not supported.")
        if (fat32 && rootEntries != 0) throw IOException("The FAT32 header is not valid.")
        if (!fat32 && clusterCount >= 65525) throw IOException("The FAT16 header is not valid.")
        rootCluster = if (fat32) b.u32(44) and 0x0FFFFFFF else 0
        fsInfoSector = if (fat32) b.u16(48) else 0
        clusterBytes = bytesPerSector * sectorsPerCluster
        val fatBytes = sectorsPerFat * bytesPerSector
        val need = (clusterCount + 2) * (if (fat32) 4 else 2)
        if (fatBytes < need || fatBytes > 64L * 1024 * 1024) throw IOException("The FAT table size is not valid.")
        fat = w.read(reserved.toLong() * bytesPerSector, fatBytes.toInt())
        if (fat32 && (rootCluster < 2 || rootCluster >= clusterCount + 2)) throw IOException("The FAT32 root folder is not valid.")
    }

    companion object {
        fun open(dev: BlockDevice): FatVolume {
            val p = Mbr.firstFat(dev)
            return FatVolume(ByteWindow(dev, p.startLba * 512, p.sectors * 512))
        }
        private const val EOC = 0x0FFFFFFFL
        const val MAX_FILE = 200L * 1024 * 1024
    }

    // ---------------------------------------------------------------- FAT table

    private fun entry(c: Long): Long = if (fat32) fat.u32((c * 4).toInt()) and 0x0FFFFFFF else fat.u16((c * 2).toInt()).toLong()

    private fun setEntry(c: Long, v: Long) {
        if (fat32) {
            val i = (c * 4).toInt()
            val keep = fat.u32(i) and 0xF0000000L
            fat.put32(i, keep or (v and 0x0FFFFFFF))
            dirtyFat.set(i / bytesPerSector)
        } else {
            val i = (c * 2).toInt()
            fat.put16(i, (if (v == EOC) 0xFFFF else v.toInt()))
            dirtyFat.set(i / bytesPerSector)
        }
    }

    private fun isEnd(v: Long) = if (fat32) v >= 0x0FFFFFF8 else v >= 0xFFF8
    private fun validCluster(c: Long) = c >= 2 && c < clusterCount + 2

    private fun chain(first: Long): List<Long> {
        val out = ArrayList<Long>()
        var c = first
        while (true) {
            if (!validCluster(c)) throw IOException("A FAT cluster chain is broken.")
            out += c
            if (out.size > clusterCount) throw IOException("A FAT cluster chain loops.")
            val n = entry(c)
            if (isEnd(n)) return out
            c = n
        }
    }

    private fun freeChain(first: Long) { if (first != 0L) chain(first).forEach { setEntry(it, 0) } }

    private fun allocate(n: Int): List<Long> {
        val out = ArrayList<Long>(n)
        var c = 2L
        while (out.size < n && c < clusterCount + 2) { if (entry(c) == 0L) out += c; c++ }
        if (out.size < n) throw IOException("The boot partition is full.")
        out.forEachIndexed { i, cl -> setEntry(cl, if (i == out.lastIndex) EOC else out[i + 1]) }
        return out
    }

    private fun clusterPos(c: Long) = (firstDataSector + (c - 2) * sectorsPerCluster) * bytesPerSector

    // ---------------------------------------------------------------- directories

    data class Entry(val name: String, val isDir: Boolean, val firstCluster: Long, val size: Long, internal val slots: List<Long>, internal val shortName: String)

    /** Where the 32-byte slots of a folder live. [dirCluster] 0 means the root folder. */
    private fun slotPositions(dirCluster: Long): List<Long> {
        val out = ArrayList<Long>()
        if (dirCluster == 0L && !fat32) {
            val start = (reserved + fats * sectorsPerFat) * bytesPerSector
            for (i in 0 until rootEntries) out += start + i * 32L
        } else {
            for (c in chain(if (dirCluster == 0L) rootCluster else dirCluster)) {
                val p = clusterPos(c)
                for (i in 0 until clusterBytes / 32) out += p + i * 32L
            }
        }
        return out
    }

    fun list(dirCluster: Long = 0): List<Entry> {
        val pos = slotPositions(dirCluster)
        val out = ArrayList<Entry>()
        val lfn = StringBuilder(); val lfnSlots = ArrayList<Long>(); var lfnSum = -1
        val buf = ByteArray(32)
        for (p in pos) {
            w.read(p, buf)
            val first = buf[0].toInt() and 0xff
            if (first == 0) break
            if (first == 0xE5) { lfn.clear(); lfnSlots.clear(); continue }
            val attr = buf[11].toInt() and 0xff
            if (attr == 0x0F) {
                if (first and 0x40 != 0) { lfn.clear(); lfnSlots.clear() }
                lfnSum = buf[13].toInt() and 0xff
                lfn.insert(0, lfnChars(buf)); lfnSlots += p
                continue
            }
            val short = shortName(buf)
            if (attr and 0x08 != 0) { lfn.clear(); lfnSlots.clear(); continue } // volume label
            val sum = checksum(buf.copyOfRange(0, 11))
            val name = if (lfn.isNotEmpty() && lfnSum == sum) lfn.toString() else displayShort(buf)
            val cl = (buf.u16(20).toLong() shl 16) or buf.u16(26).toLong()
            val slots = (if (lfn.isNotEmpty() && lfnSum == sum) lfnSlots.toList() else emptyList()) + p
            if (short != ".          " && short != "..         ") out += Entry(name, attr and 0x10 != 0, if (fat32) cl else cl and 0xffff, buf.u32(28), slots, short)
            lfn.clear(); lfnSlots.clear()
        }
        return out
    }

    private fun lfnChars(b: ByteArray): String {
        val sb = StringBuilder()
        for (i in intArrayOf(1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30)) {
            val c = b.u16(i)
            if (c == 0 || c == 0xFFFF) break
            sb.append(c.toChar())
        }
        return sb.toString()
    }

    private fun shortName(b: ByteArray) = String(b, 0, 11, Charsets.ISO_8859_1)

    private fun displayShort(b: ByteArray): String {
        val n = String(b, 0, 8, Charsets.ISO_8859_1).trimEnd(); val e = String(b, 8, 3, Charsets.ISO_8859_1).trimEnd()
        val lowerBase = b[12].toInt() and 0x08 != 0; val lowerExt = b[12].toInt() and 0x10 != 0
        val nn = if (lowerBase) n.lowercase() else n; val ee = if (lowerExt) e.lowercase() else e
        return if (ee.isEmpty()) nn else "$nn.$ee"
    }

    private fun checksum(short: ByteArray): Int {
        var s = 0
        for (x in short) s = (((s and 1) shl 7) + (s ushr 1) + (x.toInt() and 0xff)) and 0xff
        return s
    }

    fun find(dirCluster: Long, name: String): Entry? = list(dirCluster).firstOrNull { it.name.equals(name, ignoreCase = true) }

    /** Resolves `a` or `dir/a` (one folder deep at most). Returns (folder cluster, file name). */
    private fun resolve(path: String, createDir: Boolean): Pair<Long, String> {
        val parts = path.split('/')
        require(parts.size in 1..2 && parts.all { validLongName(it) }) { "bad path $path" }
        if (parts.size == 1) return 0L to parts[0]
        val d = find(0, parts[0])
        val cl = when {
            d != null && d.isDir -> d.firstCluster
            d != null -> throw IOException("${parts[0]} on the card is a file, not a folder.")
            createDir -> mkdir(parts[0])
            else -> return -1L to parts[1]
        }
        return cl to parts[1]
    }

    private fun validLongName(s: String) = s.isNotEmpty() && s.length <= 64 && s != "." && s != ".." &&
        s.all { it.code in 0x20..0x7e && it !in "\"*/:<>?\\|" } && !s.endsWith('.') && !s.endsWith(' ')

    fun readFile(path: String): ByteArray? {
        val (dir, name) = resolve(path, createDir = false)
        if (dir < 0) return null
        val e = find(dir, name) ?: return null
        if (e.isDir) throw IOException("$path is a folder.")
        if (e.size > MAX_FILE) throw IOException("$path is too big.")
        val out = ByteArray(e.size.toInt())
        if (e.size == 0L) return out
        var o = 0
        for (c in chain(e.firstCluster)) {
            val n = minOf(clusterBytes, out.size - o)
            w.read(clusterPos(c), out, o, n); o += n
            if (o == out.size) break
        }
        if (o != out.size) throw IOException("$path is shorter on the card than its size says.")
        return out
    }

    /** Replaces (or creates) a file. Call [flush] afterwards. */
    fun writeFile(path: String, data: ByteArray) {
        if (data.size > MAX_FILE) throw IOException("$path is too big.")
        val (dir, name) = resolve(path, createDir = true)
        find(dir, name)?.let { old ->
            if (old.isDir) throw IOException("$path is a folder on the card.")
            freeChain(old.firstCluster); markDeleted(old.slots)
        }
        val n = ((data.size + clusterBytes - 1) / clusterBytes)
        val clusters = if (n == 0) emptyList() else allocate(n)
        val buf = ByteArray(clusterBytes)
        clusters.forEachIndexed { i, c ->
            val len = minOf(clusterBytes, data.size - i * clusterBytes)
            System.arraycopy(data, i * clusterBytes, buf, 0, len); buf.fill(0, len, clusterBytes)
            w.write(clusterPos(c), buf)
        }
        addEntry(dir, name, attr = 0x20, first = clusters.firstOrNull() ?: 0, size = data.size.toLong())
    }

    private fun mkdir(name: String): Long {
        val c = allocate(1)[0]
        val buf = ByteArray(clusterBytes)
        fun dot(at: Int, n: String, cl: Long) {
            val s = n.padEnd(11).toByteArray(Charsets.ISO_8859_1); System.arraycopy(s, 0, buf, at, 11)
            buf[at + 11] = 0x10; stamp(buf, at)
            buf.put16(at + 20, ((cl ushr 16) and 0xffff).toInt()); buf.put16(at + 26, (cl and 0xffff).toInt())
        }
        dot(0, ".", c); dot(32, "..", 0)
        w.write(clusterPos(c), buf)
        addEntry(0, name, attr = 0x10, first = c, size = 0)
        return c
    }

    private fun markDeleted(slots: List<Long>) { val one = byteArrayOf(0xE5.toByte()); slots.forEach { w.write(it, one) } }

    private fun addEntry(dir: Long, name: String, attr: Int, first: Long, size: Long) {
        val existing = list(dir).map { it.shortName }.toHashSet()
        val short = makeShortName(name, existing)
        val sum = checksum(short)
        val units = name.map { it.code } + 0
        val nLfn = (name.length + 12) / 13
        val need = nLfn + 1
        val pos = freeRun(dir, need)
        val e = ByteArray(32)
        for (k in nLfn downTo 1) {
            e.fill(0)
            e[0] = (k or if (k == nLfn) 0x40 else 0).toByte(); e[11] = 0x0F; e[13] = sum.toByte()
            val idx = intArrayOf(1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30)
            for (j in 0 until 13) {
                val u = (k - 1) * 13 + j
                e.put16(idx[j], if (u < units.size) units[u] else 0xFFFF)
            }
            w.write(pos[nLfn - k], e)
        }
        e.fill(0)
        System.arraycopy(short, 0, e, 0, 11); e[11] = attr.toByte(); stamp(e, 0)
        e.put16(20, ((first ushr 16) and 0xffff).toInt()); e.put16(26, (first and 0xffff).toInt()); e.put32(28, size)
        w.write(pos[nLfn], e)
    }

    /** [need] consecutive free slots in a folder, growing the folder by a cluster if it has none (not the FAT16 root). */
    private fun freeRun(dir: Long, need: Int): List<Long> {
        val pos = slotPositions(dir)
        val one = ByteArray(1)
        var run = ArrayList<Long>()
        for (p in pos) {
            w.read(p, one)
            val f = one[0].toInt() and 0xff
            if (f == 0 || f == 0xE5) { run.add(p); if (run.size == need) return run } else run = ArrayList()
        }
        if (dir == 0L && !fat32) throw IOException("The boot partition's root folder is full.")
        val last = chain(if (dir == 0L) rootCluster else dir).last()
        val c = allocate(1)[0]
        setEntry(last, c)
        w.write(clusterPos(c), ByteArray(clusterBytes))
        return freeRun(dir, need)
    }

    private fun makeShortName(name: String, taken: Set<String>): ByteArray {
        val ok = "!#$%&'()-@^_`{}~"
        fun clean(s: String) = s.uppercase().filter { it in 'A'..'Z' || it in '0'..'9' || it in ok }
        val dot = name.lastIndexOf('.')
        val base = clean(if (dot > 0) name.substring(0, dot) else name).ifEmpty { "VF" }
        val ext = clean(if (dot > 0) name.substring(dot + 1) else "").take(3)
        for (i in 1..999999) {
            val tail = "~$i"
            val s = (base.take(8 - tail.length) + tail).padEnd(8) + ext.padEnd(3)
            if (s !in taken) return s.toByteArray(Charsets.ISO_8859_1)
        }
        throw IOException("No short name left for $name.")
    }

    private fun stamp(e: ByteArray, at: Int) {
        val c = java.util.Calendar.getInstance()
        val time = (c.get(java.util.Calendar.HOUR_OF_DAY) shl 11) or (c.get(java.util.Calendar.MINUTE) shl 5) or (c.get(java.util.Calendar.SECOND) / 2)
        val date = ((c.get(java.util.Calendar.YEAR) - 1980).coerceIn(0, 127) shl 9) or ((c.get(java.util.Calendar.MONTH) + 1) shl 5) or c.get(java.util.Calendar.DAY_OF_MONTH)
        e.put16(at + 14, time); e.put16(at + 16, date); e.put16(at + 18, date); e.put16(at + 22, time); e.put16(at + 24, date)
    }

    /** Writes the changed parts of the FAT to every copy, and the FAT32 free-space note. */
    fun flush() {
        val fatStart = reserved.toLong() * bytesPerSector
        var s = dirtyFat.nextSetBit(0)
        while (s >= 0) {
            val off = s * bytesPerSector
            for (k in 0 until fats) w.write(fatStart + k * sectorsPerFat * bytesPerSector + off, fat, off, bytesPerSector)
            s = dirtyFat.nextSetBit(s + 1)
        }
        dirtyFat.clear()
        if (fat32 && fsInfoSector in 1 until reserved) {
            val p = fsInfoSector.toLong() * bytesPerSector
            val fi = w.read(p, 512)
            if (fi.u32(0) == 0x41615252L && fi.u32(484) == 0x61417272L) {
                var free = 0L; var next = 0xFFFFFFFFL
                for (c in 2 until clusterCount + 2) if (entry(c) == 0L) { free++; if (next == 0xFFFFFFFFL) next = c }
                fi.put32(488, free); fi.put32(492, next)
                w.write(p, fi)
            }
        }
    }
}
