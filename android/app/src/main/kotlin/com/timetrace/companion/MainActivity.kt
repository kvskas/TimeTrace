package com.timetrace.companion

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import com.timetrace.companion.ui.MainViewModel
import com.timetrace.companion.ui.screens.MusicScreen
import com.timetrace.companion.ui.screens.OverviewScreen
import com.timetrace.companion.ui.screens.SettingsScreen
import com.timetrace.companion.ui.screens.SyncScreen
import com.timetrace.companion.ui.theme.TimeTraceTheme
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class MainActivity : ComponentActivity() {
    private val viewModel: MainViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            TimeTraceTheme {
                TimeTraceCompanionRoot(viewModel = viewModel)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TimeTraceCompanionRoot(viewModel: MainViewModel) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    var selectedTab by remember { mutableIntStateOf(0) }
    var pendingExportOnlyUnsynced by remember { mutableStateOf(true) }

    val statusBanner by viewModel.statusBanner.collectAsStateWithLifecycle()
    val snackbarHostState = remember { SnackbarHostState() }

    LaunchedEffect(statusBanner) {
        val msg = statusBanner ?: return@LaunchedEffect
        snackbarHostState.showSnackbar(msg)
        viewModel.clearBanner()
    }

    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                viewModel.onAppResumed()
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    val qrLauncher = rememberLauncherForActivityResult(ScanContract()) { result ->
        val contents = result.contents ?: return@rememberLauncherForActivityResult
        viewModel.handleScannedPairingUri(contents)
    }

    val cameraPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted ->
        if (granted) {
            qrLauncher.launch(buildScanOptions())
        } else {
            viewModel.setBanner("需要相机权限才能扫描配对二维码")
        }
    }

    val notifPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted ->
        if (granted) {
            viewModel.setForegroundKeepAliveEnabled(true)
        } else {
            viewModel.setBanner("未授予通知权限，无法开启常驻保活服务")
        }
    }

    val exportDocLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("application/json")
    ) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        val stream = runCatching { context.contentResolver.openOutputStream(uri) }.getOrNull()
        if (stream == null) {
            viewModel.setBanner("无法创建导出文件")
            return@rememberLauncherForActivityResult
        }
        viewModel.exportOfflinePackage(stream, pendingExportOnlyUnsynced)
    }

    val titles = listOf("TimeTrace 概览", "听歌记录", "配对与同步", "体检与设置")

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(titles[selectedTab]) }
            )
        },
        snackbarHost = { SnackbarHost(snackbarHostState) },
        bottomBar = {
            CompanionBottomBar(
                selectedTab = selectedTab,
                onSelectTab = { selectedTab = it },
                viewModel = viewModel
            )
        }
    ) { innerPadding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding)
        ) {
            when (selectedTab) {
                0 -> OverviewTab(
                    viewModel = viewModel,
                    onOpenSyncTab = { selectedTab = 2 },
                    onOpenSettingsTab = { selectedTab = 3 }
                )

                1 -> MusicTab(
                    viewModel = viewModel,
                    onOpenSettingsTab = { selectedTab = 3 }
                )

                2 -> SyncTab(
                    viewModel = viewModel,
                    onScanQr = {
                        val hasCam = ContextCompat.checkSelfPermission(
                            context,
                            Manifest.permission.CAMERA
                        ) == PackageManager.PERMISSION_GRANTED
                        if (hasCam) {
                            qrLauncher.launch(buildScanOptions())
                        } else {
                            cameraPermissionLauncher.launch(Manifest.permission.CAMERA)
                        }
                    },
                    onExportOffline = { onlyUnsynced ->
                        pendingExportOnlyUnsynced = onlyUnsynced
                        val stamp = SimpleDateFormat("yyyyMMdd_HHmm", Locale.US).format(Date())
                        exportDocLauncher.launch("timetrace_${stamp}.ttsync")
                    }
                )

                3 -> SettingsTab(
                    viewModel = viewModel,
                    onToggleKeepAlive = { enabled ->
                        if (enabled && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                            val granted = ContextCompat.checkSelfPermission(
                                context,
                                Manifest.permission.POST_NOTIFICATIONS
                            ) == PackageManager.PERMISSION_GRANTED
                            if (!granted) {
                                notifPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                                return@SettingsTab
                            }
                        }
                        viewModel.setForegroundKeepAliveEnabled(enabled)
                    }
                )
            }
        }
    }
}

@Composable
private fun CompanionBottomBar(
    selectedTab: Int,
    onSelectTab: (Int) -> Unit,
    viewModel: MainViewModel
) {
    val pendingCount by viewModel.pendingCount.collectAsStateWithLifecycle()
    val health by viewModel.health.collectAsStateWithLifecycle()

    NavigationBar {
        NavigationBarItem(
            selected = selectedTab == 0,
            onClick = { onSelectTab(0) },
            icon = { Icon(Icons.Rounded.BarChart, contentDescription = "概览") },
            label = { Text("概览") }
        )
        NavigationBarItem(
            selected = selectedTab == 1,
            onClick = { onSelectTab(1) },
            icon = { Icon(Icons.Rounded.MusicNote, contentDescription = "听歌") },
            label = { Text("听歌") }
        )
        NavigationBarItem(
            selected = selectedTab == 2,
            onClick = { onSelectTab(2) },
            icon = {
                BadgedBox(
                    badge = {
                        if (pendingCount > 0) {
                            Badge { Text(if (pendingCount > 99) "99+" else pendingCount.toString()) }
                        }
                    }
                ) {
                    Icon(Icons.Rounded.Sync, contentDescription = "同步")
                }
            },
            label = { Text("同步") }
        )
        NavigationBarItem(
            selected = selectedTab == 3,
            onClick = { onSelectTab(3) },
            icon = {
                BadgedBox(
                    badge = {
                        if (health.hasCriticalIssue) {
                            Badge()
                        }
                    }
                ) {
                    Icon(Icons.Rounded.Settings, contentDescription = "设置")
                }
            },
            label = { Text("设置") }
        )
    }
}

@Composable
private fun OverviewTab(
    viewModel: MainViewModel,
    onOpenSyncTab: () -> Unit,
    onOpenSettingsTab: () -> Unit
) {
    val prefs by viewModel.prefs.collectAsStateWithLifecycle()
    val health by viewModel.health.collectAsStateWithLifecycle()
    val pendingCount by viewModel.pendingCount.collectAsStateWithLifecycle()
    val isSyncing by viewModel.isSyncing.collectAsStateWithLifecycle()
    val dayOptions by viewModel.dayOptions.collectAsStateWithLifecycle()
    val selectedDayIndex by viewModel.selectedDayIndex.collectAsStateWithLifecycle()
    val overview by viewModel.dayOverview.collectAsStateWithLifecycle()

    OverviewScreen(
        prefs = prefs,
        health = health,
        pendingCount = pendingCount,
        isSyncing = isSyncing,
        dayOptions = dayOptions,
        selectedDayIndex = selectedDayIndex,
        overview = overview,
        onSelectDay = viewModel::selectDay,
        onSyncClick = viewModel::triggerManualSync,
        onOpenSyncTab = onOpenSyncTab,
        onOpenSettingsTab = onOpenSettingsTab
    )
}

@Composable
private fun MusicTab(
    viewModel: MainViewModel,
    onOpenSettingsTab: () -> Unit
) {
    val health by viewModel.health.collectAsStateWithLifecycle()
    val nowPlaying by viewModel.nowPlaying.collectAsStateWithLifecycle()
    val recentPlays by viewModel.recentPlays.collectAsStateWithLifecycle()
    val appsMap by viewModel.appsMap.collectAsStateWithLifecycle()
    val whitelistApps by viewModel.whitelistApps.collectAsStateWithLifecycle()
    val allInstalledLoaded by viewModel.allInstalledAppsLoaded.collectAsStateWithLifecycle()

    MusicScreen(
        coverStore = viewModel.coverStore,
        nowPlaying = nowPlaying,
        recentPlays = recentPlays,
        appsMap = appsMap,
        whitelistApps = whitelistApps,
        allInstalledLoaded = allInstalledLoaded,
        hasNotificationPermission = health.hasNotificationListener,
        onToggleWhitelist = viewModel::toggleMusicWhitelist,
        onLoadAllApps = viewModel::refreshWhitelistApps,
        onOpenSettingsTab = onOpenSettingsTab
    )
}

@Composable
private fun SyncTab(
    viewModel: MainViewModel,
    onScanQr: () -> Unit,
    onExportOffline: (Boolean) -> Unit
) {
    val prefs by viewModel.prefs.collectAsStateWithLifecycle()
    val pendingCount by viewModel.pendingCount.collectAsStateWithLifecycle()
    val isSyncing by viewModel.isSyncing.collectAsStateWithLifecycle()
    val isDiscovering by viewModel.isDiscovering.collectAsStateWithLifecycle()
    val discoveredPcs by viewModel.discoveredPcs.collectAsStateWithLifecycle()

    SyncScreen(
        prefs = prefs,
        pendingCount = pendingCount,
        isSyncing = isSyncing,
        isDiscovering = isDiscovering,
        discoveredPcs = discoveredPcs,
        onScanQr = onScanQr,
        onDiscover = viewModel::discoverPcs,
        onSaveAndTest = { host, port, token ->
            viewModel.saveAndTestPairing(host, port, token)
        },
        onSyncNow = viewModel::triggerManualSync,
        onClearPairing = viewModel::clearPairing,
        onExportOffline = onExportOffline
    )
}

@Composable
private fun SettingsTab(
    viewModel: MainViewModel,
    onToggleKeepAlive: (Boolean) -> Unit
) {
    val prefs by viewModel.prefs.collectAsStateWithLifecycle()
    val health by viewModel.health.collectAsStateWithLifecycle()

    SettingsScreen(
        prefs = prefs,
        health = health,
        onToggleKeepAlive = onToggleKeepAlive,
        onToggleAllowHttpsCover = viewModel::setAllowHttpsCoverFetch,
        onSaveDeviceName = viewModel::setDeviceName,
        onAutostartConfirmedChange = viewModel::setMiuiAutostartConfirmed,
        onCleanupCache = viewModel::cleanupSyncedCacheNow
    )
}

private fun buildScanOptions(): ScanOptions = ScanOptions().apply {
    setDesiredBarcodeFormats(ScanOptions.QR_CODE)
    setPrompt("请扫描 PC 端 TimeTrace 配对二维码")
    setBeepEnabled(false)
    setOrientationLocked(true)
    setCaptureActivity(PortraitCaptureActivity::class.java)
}
