package com.victorious.flash.android.piserver

import android.content.Context
import java.io.File
import java.io.IOException

/**
 * Where a prepared card's boot files wait between "Prepare" and the write (app no-backup storage). They include the
 * Pi's private host key and the Wi-Fi password, so they are deleted as soon as the card holds them.
 */
object PiCardFiles {
    fun dir(ctx: Context) = File(ctx.noBackupFilesDir, "pi-card")
    fun serversDir(ctx: Context) = File(ctx.noBackupFilesDir, "pi-servers")

    fun save(ctx: Context, files: Map<String, ByteArray>): File {
        clear(ctx)
        val d = dir(ctx); d.mkdirs(); SavedServer.restrict(d)
        for ((path, data) in files) {
            require(path in BootCard.ALLOWED)
            val f = File(d, path); f.parentFile!!.mkdirs(); SavedServer.restrict(f.parentFile!!)
            f.writeBytes(data); SavedServer.restrict(f)
        }
        return d
    }

    /** Reads the prepared files back. Only this app's own folder is accepted. */
    fun load(ctx: Context, d: File): LinkedHashMap<String, ByteArray> {
        if (d.canonicalFile != dir(ctx).canonicalFile) throw IOException("Pi server files come only from this app's own folder.")
        val out = linkedMapOf<String, ByteArray>()
        for (p in BootCard.ALLOWED) File(d, p).takeIf { it.isFile }?.let { out[p] = it.readBytes() }
        if ("user-data" !in out || "meta-data" !in out) throw IOException("The Pi server files are missing. Prepare them again.")
        return out
    }

    fun clear(ctx: Context) { dir(ctx).deleteRecursively() }

    fun hasPrepared(ctx: Context) = File(dir(ctx), "user-data").isFile

    fun servers(ctx: Context): List<SavedServer> = serversDir(ctx).listFiles()?.sortedByDescending { it.lastModified() }
        ?.mapNotNull { runCatching { SavedServer.load(it) }.getOrNull() } ?: emptyList()
}
