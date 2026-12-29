package com.victorious.flash.android

import android.content.Intent
import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.victorious.flash.android.piserver.PiServerFiles
import com.victorious.flash.android.piserver.PiServerViewModel
import com.victorious.flash.android.piserver.PiUi
import com.victorious.flash.android.ui.Danger
import com.victorious.flash.android.ui.Electric
import com.victorious.flash.android.ui.Panel

@Composable
private fun PiCard(title: String, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth().padding(vertical = 6.dp).background(Panel, RoundedCornerShape(12.dp)).padding(14.dp)) {
        Text(title, color = Electric, fontWeight = FontWeight.Bold, fontSize = 17.sp); Spacer(Modifier.height(6.dp)); content()
    }
}

@Composable
private fun Toggle(label: String, on: Boolean, enabled: Boolean = true, set: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().selectable(on, enabled = enabled) { set(!on) }.padding(vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
        Checkbox(on, set, enabled = enabled); Text(label)
    }
}

@Composable
private fun Field(label: String, value: String, enabled: Boolean, secret: Boolean = false, number: Boolean = false, set: (String) -> Unit) =
    OutlinedTextField(value, set, label = { Text(label) }, singleLine = true, enabled = enabled, modifier = Modifier.fillMaxWidth(),
        visualTransformation = if (secret) PasswordVisualTransformation() else androidx.compose.ui.text.input.VisualTransformation.None,
        keyboardOptions = KeyboardOptions(keyboardType = if (number) KeyboardType.Number else if (secret) KeyboardType.Password else KeyboardType.Text))

/** Step 3b: turn the card into a WireGuard and/or Headscale server that sets itself up on first boot. */
@Composable
fun PiServerSetupCard(p: PiUi, vm: PiServerViewModel, imageIsPi: Boolean, writing: Boolean) = PiCard("Pi server setup (optional)") {
    Text("Makes this SD card set itself up as a VPN server the first time the Raspberry Pi boots. Every key is made on this phone; the WireGuard server key is made on the Pi.", fontSize = 13.sp)
    Toggle("Set this card up as a Pi server", p.enabled, enabled = !writing && (imageIsPi || p.enabled)) { vm.setEnabled(it) }
    if (!imageIsPi && !p.enabled) Text("Pick a Raspberry Pi OS image (.img.xz) in step 2 first.", fontSize = 13.sp)
    if (!p.enabled) return@PiCard
    val f = p.form; val on = !writing && p.busy.isEmpty()
    Field("Pi name", f.hostname, on) { v -> vm.edit { it.copy(hostname = v.lowercase()) } }
    Field("User name on the Pi", f.username, on) { v -> vm.edit { it.copy(username = v.lowercase()) } }
    Field("Time zone", f.timezone.orEmpty(), on) { v -> vm.edit { it.copy(timezone = v) } }
    Toggle("WireGuard VPN server", f.wireguardOn, on) { v -> vm.edit { it.copy(wireguardOn = v) } }
    if (f.wireguardOn) {
        Field("WireGuard port", f.wgPort, on, number = true) { v -> vm.edit { it.copy(wgPort = v) } }
        Field("Devices that will connect (names, comma separated)", f.devices, on) { v -> vm.edit { it.copy(devices = v) } }
        Text("Outside your home, forward this UDP port on your router to the Pi.", fontSize = 12.sp)
    }
    Toggle("Headscale server (for Tailscale apps)", f.headscaleOn, on) { v -> vm.edit { it.copy(headscaleOn = v) } }
    if (f.headscaleOn) {
        Field("Headscale address (https://your.domain)", f.serverUrl, on) { v -> vm.edit { it.copy(serverUrl = v) } }
        Field("Headscale port", f.hsPort, on, number = true) { v -> vm.edit { it.copy(hsPort = v) } }
        Text("Headscale ${PiServerFiles.HEADSCALE_VERSION} is downloaded from its GitHub release and checked against the release's checksums. Outside your home it needs a domain with HTTPS in front of it.", fontSize = 12.sp)
    }
    Toggle("Wi-Fi", f.wifiOn, on) { v -> vm.edit { it.copy(wifiOn = v) } }
    if (f.wifiOn) {
        Field("Wi-Fi name", f.ssid, on) { v -> vm.edit { it.copy(ssid = v) } }
        Field("Wi-Fi password", f.wifiPassword, on, secret = true) { v -> vm.edit { it.copy(wifiPassword = v) } }
        Field("Wi-Fi country (two letters)", f.country, on) { v -> vm.edit { it.copy(country = v.uppercase()) } }
    } else Text("Without Wi-Fi, plug the Pi into your router with a network cable.", fontSize = 12.sp)
    Toggle("Network over the USB cable too (Pi Zero, 4, 5)", f.usbGadget, on) { v -> vm.edit { it.copy(usbGadget = v) } }
    Spacer(Modifier.height(6.dp))
    if (p.prepared == null) Button(onClick = { vm.prepare() }, enabled = on) { Text("Prepare setup files") }
    else {
        Text("✔ Setup files for ${p.prepared} are ready. They go on the card right after the image is verified.", color = Electric, fontWeight = FontWeight.Bold)
        if (p.addresses.isNotEmpty()) Text("Tunnel addresses: " + p.addresses.joinToString { "${it.first} ${it.second}" }, fontSize = 12.sp)
    }
    if (p.busy.isNotEmpty()) Text(p.busy, color = Electric)
    if (p.error.isNotEmpty()) Text(p.error, color = Danger)
}

/** After the Pi's first boot: read its WireGuard public key off the card and make each device's config. */
@Composable
fun PiServerFinishCard(p: PiUi, vm: PiServerViewModel, deviceName: String?, writing: Boolean) {
    if (p.servers.isEmpty()) return
    val ctx = LocalContext.current
    PiCard("Finish a Pi server") {
        Text("1. Put the card in the Pi and power it on. 2. Wait about 5 minutes for setup. 3. Shut the Pi down, then plug the card into this phone again (step 3). 4. Read the card.", fontSize = 13.sp)
        p.servers.forEach { h ->
            Row(Modifier.fillMaxWidth().selectable(p.finishFor == h) { vm.pickFinish(h) }, verticalAlignment = Alignment.CenterVertically) {
                RadioButton(p.finishFor == h, { vm.pickFinish(h) }); Text(h)
            }
        }
        if (p.finishFor == null) return@PiCard
        Button(onClick = { vm.readCard(deviceName) }, enabled = !writing && p.busy.isEmpty() && deviceName != null) { Text("Read the card") }
        p.setupResult?.let { Text("Setup report from the Pi:\n$it", fontSize = 12.sp, fontFamily = FontFamily.Monospace) }
        if (p.serverPublic != null) {
            Text("WireGuard server key: ${p.serverPublic}", fontSize = 12.sp)
            Field("How devices reach the Pi (domain or ${p.finishFor}.local)", p.endpoint, true) { vm.setEndpoint(it) }
            Button(onClick = { vm.makeConfigs() }) { Text("Make device configs") }
        }
        if (p.busy.isNotEmpty()) Text(p.busy, color = Electric)
        if (p.error.isNotEmpty()) Text(p.error, color = Danger)
        p.configs.forEach { c ->
            Spacer(Modifier.height(8.dp))
            Text(c.name, fontWeight = FontWeight.Bold)
            Text("Scan this in the WireGuard app on ${c.name}. It holds that device's private key, so only show it to that device.", fontSize = 12.sp)
            val qr = remember(c.text) { qrBitmap(c.text, 640) }
            Image(qr.asImageBitmap(), contentDescription = "WireGuard QR code for ${c.name}", modifier = Modifier.size(260.dp).background(androidx.compose.ui.graphics.Color.White))
            OutlinedButton(onClick = {
                ctx.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, c.text)
                    .putExtra(Intent.EXTRA_SUBJECT, "${p.finishFor}-${c.name}.conf"), "Send ${c.name}'s WireGuard config"))
            }) { Text("Share ${c.name}'s config") }
        }
    }
}

private fun qrBitmap(text: String, size: Int): Bitmap {
    val m = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, size, size, mapOf(EncodeHintType.MARGIN to 2))
    val px = IntArray(size * size) { i -> if (m.get(i % size, i / size)) android.graphics.Color.BLACK else android.graphics.Color.WHITE }
    return Bitmap.createBitmap(px, size, size, Bitmap.Config.ARGB_8888)
}
