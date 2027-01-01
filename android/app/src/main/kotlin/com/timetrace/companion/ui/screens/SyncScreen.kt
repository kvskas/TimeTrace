package com.timetrace.companion.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.FileDownload
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import com.timetrace.companion.data.prefs.AppPrefsState
import com.timetrace.companion.sync.DiscoveredPc
import com.timetrace.companion.ui.components.TimeFormat

@Composable
fun SyncScreen(
    prefs: AppPrefsState,
    pendingCount: Int,
    isSyncing: Boolean,
    isDiscovering: Boolean,
    discoveredPcs: List<DiscoveredPc>,
    onScanQr: () -> Unit,
    onDiscover: () -> Unit,
    onSaveAndTest: (host: String, port: Int, token: String) -> Unit,
    onSyncNow: () -> Unit,
    onClearPairing: () -> Unit,
    onExportOffline: (onlyUnsynced: Boolean) -> Unit
) {
    var hostInput by remember { mutableStateOf(prefs.pairedHost.orEmpty()) }
    var portInput by remember { mutableStateOf(prefs.pairedPort.toString()) }
    var tokenInput by remember { mutableStateOf(prefs.pairedToken.orEmpty()) }
    var exportOnlyUnsynced by remember { mutableStateOf(true) }

    LaunchedEffect(prefs.pairedHost, prefs.pairedPort, prefs.pairedToken) {
        if (hostInput.isBlank() && !prefs.pairedHost.isNullOrBlank()) {
            hostInput = prefs.pairedHost
        }
        if (!prefs.pairedToken.isNullOrBlank() && tokenInput.isBlank()) {
            tokenInput = prefs.pairedToken
        }
        portInput = prefs.pairedPort.toString()
    }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        item {
            Card(
                modifier = Modifier.fillMaxWidth(),
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface)
            ) {
                Column(modifier = Modifier.padding(16.dp)) {
                    Text(
                        text = if (prefs.isPaired) "已配对电脑" else "尚未配对电脑",
                        style = MaterialTheme.typography.titleMedium
                    )
                    Spacer(Modifier.height(6.dp))
                    Text(
                        text = if (prefs.isPaired) {
                            "${prefs.pairedPcName ?: "TimeTrace PC"} · ${prefs.pairedHost}:${prefs.pairedPort}"
                        } else {
                            "在电脑端打开 TimeTrace → 设置 → 手机同步，扫描二维码或手动填入地址与密钥。"
                        },
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                    if (prefs.lastSyncTs != null) {
                        Spacer(Modifier.height(4.dp))
                        Text(
                            text = "上次同步：${TimeFormat.formatTimestamp(prefs.lastSyncTs)}" +
                                (prefs.lastSyncSummary?.let { "（$it）" } ?: ""),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                    Spacer(Modifier.height(12.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(onClick = onScanQr) {
                            Icon(Icons.Rounded.QrCodeScanner, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(6.dp))
                            Text("扫描二维码")
                        }
                        if (prefs.isPaired) {
                            OutlinedButton(onClick = onSyncNow, enabled = !isSyncing) {
                                if (isSyncing) {
                                    CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                                } else {
                                    Icon(Icons.Rounded.Sync, contentDescription = null, modifier = Modifier.size(18.dp))
                                }
                                Spacer(Modifier.width(6.dp))
                                Text("同步 ($pendingCount)")
                            }
                        }
                    }
                    if (prefs.isPaired) {
                        TextButton(onClick = onClearPairing) {
                            Text("解除配对", color = MaterialTheme.colorScheme.error)
                        }
                    }
                }
            }
        }

        item {
            Card(
                modifier = Modifier.fillMaxWidth(),
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface)
            ) {
                Column(modifier = Modifier.padding(16.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text(text = "局域网自动发现", style = MaterialTheme.typography.titleMedium)
                        OutlinedButton(onClick = onDiscover, enabled = !isDiscovering) {
                            if (isDiscovering) {
                                CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                            } else {
                                Icon(Icons.Rounded.Search, contentDescription = null, modifier = Modifier.size(18.dp))
                            }
                            Spacer(Modifier.width(6.dp))
                            Text("自动发现 PC")
                        }
                    }
                    if (discoveredPcs.isNotEmpty()) {
                        Spacer(Modifier.height(8.dp))
                        Text(
                            text = "点击结果自动填入 IP 和端口（密钥需与 PC 端一致）",
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                }
            }
        }

        if (discoveredPcs.isNotEmpty()) {
            items(discoveredPcs, key = { "${it.hostName}:${it.port}" }) { pc ->
                Card(
                    modifier = Modifier.fillMaxWidth(),
                    colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceVariant)
                ) {
                    Column(modifier = Modifier.padding(12.dp)) {
                        Text(
                            text = "${pc.hostName} (:${pc.port})",
                            style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.SemiBold)
                        )
                        Spacer(Modifier.height(4.dp))
                        pc.candidateIps.forEach { ip ->
                            TextButton(
                                onClick = {
                                    hostInput = ip
                                    portInput = pc.port.toString()
                                },
                                contentPadding = PaddingValues(horizontal = 4.dp, vertical = 2.dp)
                            ) {
                                Text("使用 $ip:${pc.port}")
                            }
                        }
                    }
                }
            }
        }

        item {
            Card(
                modifier = Modifier.fillMaxWidth(),
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface)
            ) {
                Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(text = "手动连接配置", style = MaterialTheme.typography.titleMedium)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedTextField(
                            value = hostInput,
                            onValueChange = { hostInput = it },
                            label = { Text("PC 局域网 IP") },
                            placeholder = { Text("192.168.31.102") },
                            singleLine = true,
                            modifier = Modifier.weight(1f)
                        )
                        OutlinedTextField(
                            value = portInput,
                            onValueChange = { portInput = it.filter { ch -> ch.isDigit() } },
                            label = { Text("端口") },
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                            modifier = Modifier.width(100.dp)
                        )
                    }
                    OutlinedTextField(
                        value = tokenInput,
                        onValueChange = { tokenInput = it },
                        label = { Text("配对密钥 Token") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth()
                    )
                    Button(
                        onClick = {
                            onSaveAndTest(
                                hostInput,
                                portInput.toIntOrNull() ?: 47832,
                                tokenInput
                            )
                        },
                        enabled = !isSyncing,
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Text("保存并测试连接")
                    }
                }
            }
        }

        item {
            Card(
                modifier = Modifier.fillMaxWidth(),
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface)
            ) {
                Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(text = "离线同步包 (.ttsync)", style = MaterialTheme.typography.titleMedium)
                    Text(
                        text = "不方便同 Wi-Fi 时，可导出 .ttsync 文件发送到电脑端「导入离线包」。",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text(text = "仅导出尚未同步的新记录", style = MaterialTheme.typography.bodyMedium)
                        Switch(checked = exportOnlyUnsynced, onCheckedChange = { exportOnlyUnsynced = it })
                    }
                    OutlinedButton(
                        onClick = { onExportOffline(exportOnlyUnsynced) },
                        enabled = !isSyncing,
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Icon(Icons.Rounded.FileDownload, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("导出 .ttsync 离线包")
                    }
                }
            }
        }
    }
}
