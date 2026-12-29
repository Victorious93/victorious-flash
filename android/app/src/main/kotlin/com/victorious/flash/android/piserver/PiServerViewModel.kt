package com.victorious.flash.android.piserver

import android.app.Application
import android.content.Context
import android.hardware.usb.UsbManager
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.victorious.flash.android.otg.ScsiBlockDevice
import com.victorious.flash.android.otg.UsbBulkTransport
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

data class ClientConfig(val name: String, val text: String)

data class PiUi(
    val enabled: Boolean = false,
    val form: PiServerForm = PiServerForm(timezone = defaultTimezone()),
    val busy: String = "",
    val error: String = "",
    /** Hostname the waiting card files were made for, or null. */
    val prepared: String? = null,
    val addresses: List<Pair<String, String>> = emptyList(),
    val servers: List<String> = emptyList(),
    val finishFor: String? = null,
    val endpoint: String = "",
    val serverPublic: String? = null,
    val setupResult: String? = null,
    val configs: List<ClientConfig> = emptyList(),
)

private fun defaultTimezone(): String? = java.util.TimeZone.getDefault().id.takeIf { Regex("[A-Za-z0-9/_+-]{1,64}").matches(it) && !it.contains("..") }

/** The Pi server card on the OTG screen: makes every key on the phone, prepares the boot files, then reads the card after first boot. */
class PiServerViewModel(app: Application) : AndroidViewModel(app) {
    private val ctx: Context get() = getApplication()
    private val _ui = MutableStateFlow(PiUi())
    val ui: StateFlow<PiUi> = _ui

    init {
        PiCardFiles.clear(ctx) // files left from an earlier run would not match the form any more
        refreshServers()
    }

    private fun refreshServers() { _ui.value = _ui.value.copy(servers = PiCardFiles.servers(ctx).map { it.hostname }) }

    fun setEnabled(v: Boolean) { forget(); _ui.value = _ui.value.copy(enabled = v) }

    fun edit(f: (PiServerForm) -> PiServerForm) { forget(); _ui.value = _ui.value.copy(form = f(_ui.value.form), error = "") }

    /** Any change to the form throws the prepared files away, so the card always matches what is on screen. */
    private fun forget() { if (_ui.value.prepared != null) { PiCardFiles.clear(ctx); _ui.value = _ui.value.copy(prepared = null, addresses = emptyList()) } }

    /** Path to hand the writer, or null when no Pi server files are waiting. */
    fun cardDir(): String? = if (_ui.value.enabled && _ui.value.prepared != null && PiCardFiles.hasPrepared(ctx)) PiCardFiles.dir(ctx).path else null

    fun prepare() = viewModelScope.launch(Dispatchers.IO) {
        val form = _ui.value.form
        _ui.value = _ui.value.copy(busy = "Making keys on this phone…", error = "")
        try {
            val setupSh = ctx.assets.open("pi-server/setup.sh").bufferedReader().readText()
            var deb: ByteArray? = null; var debSha: String? = null
            if (form.headscaleOn) {
                _ui.value = _ui.value.copy(busy = "Downloading Headscale ${PiServerFiles.HEADSCALE_VERSION}…")
                val name = PiServerFiles.headscaleDebName()
                val sums = String(download("${PiServerFiles.headscaleReleaseBase()}/checksums.txt", 1 shl 20))
                debSha = PiServerPlan.shaFromChecksums(sums, name) ?: throw IOException("Headscale's checksums.txt has no line for $name.")
                deb = download("${PiServerFiles.headscaleReleaseBase()}/$name", 200 shl 20)
                val got = MessageDigest.getInstance("SHA-256").digest(deb).joinToString("") { "%02x".format(it) }
                if (got != debSha) throw IOException("The Headscale package does not match its published checksum. Nothing was prepared.")
            }
            val plan = PiServerPlan.make(form, setupSh, deb, debSha)
            plan.server.save(File(PiCardFiles.serversDir(ctx), plan.server.hostname))
            PiCardFiles.save(ctx, plan.files)
            _ui.value = _ui.value.copy(busy = "", prepared = plan.server.hostname, addresses = plan.bootFiles.wgAddresses)
            refreshServers()
        } catch (e: Exception) {
            PiCardFiles.clear(ctx)
            _ui.value = _ui.value.copy(busy = "", prepared = null, error = e.message ?: e.javaClass.simpleName)
        }
    }

    private fun download(url: String, max: Int): ByteArray {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 20_000; c.readTimeout = 60_000; c.instanceFollowRedirects = true
        if (c.responseCode != 200) throw IOException("Download failed (${c.responseCode}): $url")
        return c.inputStream.use { input ->
            val o = ByteArrayOutputStream(); val buf = ByteArray(1 shl 16)
            while (true) { val n = input.read(buf); if (n < 0) break; o.write(buf, 0, n); if (o.size() > max) throw IOException("Download too big: $url") }
            o.toByteArray()
        }
    }

    fun pickFinish(host: String) { _ui.value = _ui.value.copy(finishFor = host, serverPublic = null, setupResult = null, configs = emptyList(), error = "") }
    fun setEndpoint(v: String) { _ui.value = _ui.value.copy(endpoint = v.trim(), configs = emptyList()) }

    /** Reads what the Pi left on its card after first boot (the card is plugged into this phone again). */
    fun readCard(deviceName: String?) = viewModelScope.launch(Dispatchers.IO) {
        _ui.value = _ui.value.copy(busy = "Reading the card…", error = "")
        try {
            val m = ctx.getSystemService(Context.USB_SERVICE) as UsbManager
            val d = m.deviceList.values.firstOrNull { it.deviceName == deviceName } ?: throw IOException("Plug the card in (step 3) and pick it first.")
            if (!m.hasPermission(d)) throw IOException("Tap the card in step 3 to allow USB access first.")
            val after = UsbBulkTransport.open(m, d).use { t -> BootCard.readAfterBoot(ScsiBlockDevice(t).init()) }
            _ui.value = _ui.value.copy(busy = "", serverPublic = after.serverPublic, setupResult = after.result,
                error = if (after.serverPublic == null) "The card has no WireGuard server key yet. Boot the Pi with it, wait for setup to finish (a few minutes), shut it down, then try again." else "")
        } catch (e: Exception) {
            _ui.value = _ui.value.copy(busy = "", error = e.message ?: e.javaClass.simpleName)
        }
    }

    /** Builds one WireGuard config per device, from keys kept on this phone and the server key read from the card. */
    fun makeConfigs() {
        val s = _ui.value
        try {
            val server = PiCardFiles.servers(ctx).firstOrNull { it.hostname == s.finishFor } ?: throw IOException("That Pi's keys are not on this phone.")
            val port = server.wgPort ?: throw IOException("That Pi has no WireGuard server.")
            val pub = s.serverPublic ?: throw IOException("Read the card first.")
            val host = s.endpoint.ifEmpty { throw IOException("Enter how devices reach the Pi, such as vpn.example.com or ${server.hostname}.local.") }
            if (host.contains(':') && !host.startsWith('[')) throw IOException("Enter the address without a port; the port is $port.")
            val cfgs = server.clients.map { (name, addr, priv) -> ClientConfig(name, PiServerFiles.wgClientConfig(priv, addr, pub, "$host:$port")) }
            _ui.value = s.copy(configs = cfgs, error = "")
        } catch (e: Exception) {
            _ui.value = s.copy(error = e.message ?: e.javaClass.simpleName)
        }
    }
}
