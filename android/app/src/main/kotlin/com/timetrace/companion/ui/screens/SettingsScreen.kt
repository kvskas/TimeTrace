package com.timetrace.companion.ui.screens

import android.os.Build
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
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.timetrace.companion.data.prefs.AppPrefsState
import com.timetrace.companion.system.MiuiHealthChecker
import com.timetrace.companion.system.MiuiHealthSnapshot
import com.timetrace.companion.ui.theme.AmberWarn
import com.timetrace.companion.ui.theme.EmeraldOk
import com.timetrace.companion.ui.theme.RoseError

@Composable
fun SettingsScreen(
    prefs: AppPrefsState,
    health: MiuiHealthSnapshot,
    onToggleKeepAlive: (Boolean) -> Unit,
    onToggleAllowHttpsCover: (Boolean) -> Unit,
    onSaveDeviceName: (String) -> Unit,
    onAutostartConfirmedChange: (Boolean) -> Unit,
    onCleanupCache: () -> Unit
) {
    val context = LocalContext.current
    var nameInput by remember(prefs.deviceName) { mutableStateOf(prefs.deviceName) }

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
                    Text(text = "MIUI 保活与权限体检", style = MaterialTheme.typography.titleMedium)
                    Spacer(Modifier.height(4.dp))
                    Text(
                        text = "确保小米系统下屏幕时长与听歌记录稳定采集",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                    Spacer(Modifier.height(12.dp))

                    HealthRow(
                        title = "1. 使用情况访问权限",
                        desc = "用于重建应用前台活跃时长区间",
                        ok = health.hasUsageStats,
                        actionLabel = "去授权",
                        onAction = { MiuiHealthChecker.openUsageAccessSettings(context) }
                    )
                    HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))

                    HealthRow(
                        title = "2. 通知使用权",
                        desc = "用于监听 QQ音乐 / Apple Music / Spotify 媒体会话",
                        ok = health.hasNotificationListener,
                        actionLabel = "去授权",
                        onAction = { MiuiHealthChecker.openNotificationListenerSettings(context) }
                    )
                    HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))

                    if (health.needsRestrictedSettingsHint) {
                        HealthRow(
                            title = "3. 允许受限设置（Android 13+）",
                            desc = "若 MIUI 侧载安装时上述开关置灰：进入应用信息右上角 ⋮ → 允许受限设置",
                            ok = health.restrictedSettingsPassed,
                            isWarnOnly = !health.restrictedSettingsPassed,
                            actionLabel = "应用信息",
                            onAction = { MiuiHealthChecker.openAppDetailsSettings(context) }
                        )
                    } else {
                        HealthRow(
                            title = "3. 允许受限设置",
                            desc = "当前系统 API ${Build.VERSION.SDK_INT} 无需额外解锁",
                            ok = true,
                            actionLabel = null,
                            onAction = {}
                        )
                    }
                    HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))

                    HealthRow(
                        title = "4. MIUI 自启动管理",
                        desc = "打开「自启动」开关后勾选下方确认",
                        ok = health.autostartConfirmed,
                        isWarnOnly = !health.autostartConfirmed,
                        actionLabel = "去设置",
                        onAction = { MiuiHealthChecker.openMiuiAutostartSettings(context) }
                    )
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier.padding(start = 26.dp)
                    ) {
                        Checkbox(
                            checked = health.autostartConfirmed,
                            onCheckedChange = onAutostartConfirmedChange
                        )
                        Text(
                            text = "我已在 MIUI 中开启自启动",
                            style = MaterialTheme.typography.labelMedium
                        )
                    }
                    HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))

                    HealthRow(
                        title = "5. 省电策略「无限制」与多任务加锁",
                        desc = "关闭电池优化后，请在系统多任务界面长按 TimeTrace 卡片点击锁图标",
                        ok = health.ignoringBatteryOptimizations,
                        actionLabel = "去设置",
                        onAction = { MiuiHealthChecker.openBatteryOptimizationSettings(context) }
                    )
                }
            }
        }

        item {
            Card(
                modifier = Modifier.fillMaxWidth(),
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface)
            ) {
                Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(text = "采集与隐私偏好", style = MaterialTheme.typography.titleMedium)

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween
                    ) {
                        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(text = "防杀后台常驻通知", style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium))
                            Text(
                                text = "默认关闭。开启后挂载低存在感静音通知，防止 MIUI 锁屏冻结。",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        }
                        Switch(
                            checked = prefs.foregroundKeepAliveEnabled,
                            onCheckedChange = onToggleKeepAlive
                        )
                    }

                    HorizontalDivider()

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween
                    ) {
                        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(
                                text = "允许拉取播放器自带 https:// 封面直链",
                                style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium)
                            )
                            Text(
                                text = "默认关闭。仅在本地无封面时请求播放器提供的直链，不接任何第三方 API。",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                        }
                        Switch(
                            checked = prefs.allowHttpsCoverFetch,
                            onCheckedChange = onToggleAllowHttpsCover
                        )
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
                    Text(text = "设备信息", style = MaterialTheme.typography.titleMedium)
                    OutlinedTextField(
                        value = nameInput,
                        onValueChange = { nameInput = it },
                        label = { Text("设备名称") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth()
                    )
                    Button(
                        onClick = { onSaveDeviceName(nameInput) },
                        enabled = nameInput.isNotBlank() && nameInput.trim() != prefs.deviceName
                    ) {
                        Text("保存设备名称")
                    }
                    Text(
                        text = "型号：${prefs.deviceModel}\n设备 ID：${prefs.deviceId}",
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
            }
        }

        item {
            Card(
                modifier = Modifier.fillMaxWidth(),
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface)
            ) {
                Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(text = "本地缓存维护", style = MaterialTheme.typography.titleMedium)
                    Text(
                        text = "自动清理超过 30 天且已同步给 PC 的历史记录与无引用封面；未同步记录永不清理。",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                    OutlinedButton(onClick = onCleanupCache, modifier = Modifier.fillMaxWidth()) {
                        Icon(Icons.Rounded.DeleteSweep, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("立即清理 30 天前已同步缓存")
                    }
                }
            }
        }
    }
}

@Composable
private fun HealthRow(
    title: String,
    desc: String,
    ok: Boolean,
    isWarnOnly: Boolean = false,
    actionLabel: String?,
    onAction: () -> Unit
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.Top
    ) {
        Icon(
            imageVector = when {
                ok -> Icons.Rounded.CheckCircle
                isWarnOnly -> Icons.Rounded.Info
                else -> Icons.Rounded.ErrorOutline
            },
            contentDescription = null,
            tint = when {
                ok -> EmeraldOk
                isWarnOnly -> AmberWarn
                else -> RoseError
            },
            modifier = Modifier
                .padding(top = 2.dp)
                .size(20.dp)
        )
        Spacer(Modifier.width(8.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(text = title, style = MaterialTheme.typography.bodyMedium.copy(fontWeight = FontWeight.Medium))
            Text(
                text = desc,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        }
        if (actionLabel != null) {
            TextButton(onClick = onAction) {
                Text(actionLabel)
            }
        }
    }
}
