package com.timetrace.companion.system

import android.os.Build
import java.util.Locale

enum class RomType {
    XIAOMI,
    HUAWEI,
    HONOR,
    OPPO_COLOROS,
    VIVO,
    SAMSUNG,
    MEIZU,
    GENERIC
}

data class RomProfile(
    val type: RomType,
    val displayName: String,
    val requiresAutostartStep: Boolean,
    val restrictedSettingsDesc: String,
    val autostartTitle: String,
    val autostartDesc: String,
    val autostartCheckboxLabel: String,
    val batteryTitle: String,
    val batteryDesc: String
)

object RomDetector {
    private const val RESTRICTED_SETTINGS_DESC =
        "若侧载安装后上述开关置灰：进入应用信息右上角 ⋮（或页面底部）→ 允许受限设置"

    fun detectCurrent(): RomProfile {
        return detect(
            manufacturer = Build.MANUFACTURER.orEmpty(),
            brand = Build.BRAND.orEmpty(),
            display = Build.DISPLAY.orEmpty(),
            getProp = ::getSystemProperty
        )
    }

    fun detect(
        manufacturer: String,
        brand: String,
        display: String = "",
        getProp: (String) -> String = { "" }
    ): RomProfile {
        val mfg = manufacturer.trim().lowercase(Locale.ROOT)
        val brd = brand.trim().lowercase(Locale.ROOT)
        val dsp = display.trim()

        val prop: (String) -> String = { key -> getProp(key).trim() }

        // 1. Xiaomi (HyperOS / MIUI)
        val miOsVersion = prop("ro.mi.os.version.name")
        val miuiVersion = prop("ro.miui.ui.version.name")
        val isXiaomiFamily = mfg in XIAOMI_BRANDS || brd in XIAOMI_BRANDS
        if (isXiaomiFamily || miOsVersion.isNotEmpty() || miuiVersion.isNotEmpty()) {
            val displayName = when {
                miOsVersion.isNotEmpty() -> "小米澎湃 OS"
                miuiVersion.isNotEmpty() -> "小米 MIUI"
                else -> "小米系统"
            }
            return buildProfile(RomType.XIAOMI, displayName)
        }

        // 2. Honor (checked before Huawei because older Honor devices may expose EMUI properties)
        val magicVersion = prop("ro.build.version.magic")
        if (mfg == "honor" || brd == "honor" || magicVersion.isNotEmpty()) {
            val displayName = if (magicVersion.isNotEmpty()) "荣耀 MagicOS" else "荣耀系统"
            return buildProfile(RomType.HONOR, displayName)
        }

        // 3. Huawei (HarmonyOS / EMUI)
        val harmonyVersion = prop("hw_sc.build.platform.version")
        val emuiVersion = prop("ro.build.version.emui")
        if (mfg == "huawei" || brd == "huawei" || harmonyVersion.isNotEmpty() || emuiVersion.isNotEmpty()) {
            val displayName = when {
                harmonyVersion.isNotEmpty() -> "华为 HarmonyOS"
                emuiVersion.isNotEmpty() -> "华为 EMUI"
                else -> "华为系统"
            }
            return buildProfile(RomType.HUAWEI, displayName)
        }

        // 4. OnePlus legacy OxygenOS (before OPPO/ColorOS group)
        val oxygenVersion = prop("ro.oxygen.version")
        val oplusRom = prop("ro.build.version.oplusrom")
        val oppoRom = prop("ro.build.version.opporom")
        if ((mfg == "oneplus" || brd == "oneplus") &&
            oxygenVersion.isNotEmpty() &&
            oplusRom.isEmpty() &&
            oppoRom.isEmpty()
        ) {
            return buildProfile(RomType.GENERIC, "OnePlus OxygenOS")
        }

        // 5. OPPO / realme / OnePlus (ColorOS / realme UI)
        val isOplusFamily = mfg in OPLUS_BRANDS || brd in OPLUS_BRANDS
        if (isOplusFamily || oplusRom.isNotEmpty() || oppoRom.isNotEmpty()) {
            val displayName = when {
                mfg == "realme" || brd == "realme" -> "realme UI"
                mfg == "oneplus" || brd == "oneplus" -> "一加 ColorOS"
                else -> "OPPO ColorOS"
            }
            return buildProfile(RomType.OPPO_COLOROS, displayName)
        }

        // 6. vivo / iQOO (OriginOS / FuntouchOS)
        val vivoOsVersion = prop("ro.vivo.os.version")
        val vivoDisplayId = prop("ro.vivo.os.build.display.id")
        val isVivoFamily = mfg in VIVO_BRANDS || brd in VIVO_BRANDS
        if (isVivoFamily || vivoOsVersion.isNotEmpty() || vivoDisplayId.isNotEmpty()) {
            val combined = "$vivoDisplayId $dsp"
            val displayName = when {
                combined.contains("OriginOS", ignoreCase = true) -> {
                    if (mfg == "iqoo" || brd == "iqoo") "iQOO OriginOS" else "vivo OriginOS"
                }
                combined.contains("Funtouch", ignoreCase = true) -> "vivo FuntouchOS"
                mfg == "iqoo" || brd == "iqoo" -> "iQOO OriginOS"
                else -> "vivo 系统"
            }
            return buildProfile(RomType.VIVO, displayName)
        }

        // 7. Samsung (One UI)
        if (mfg == "samsung" || brd == "samsung") {
            return buildProfile(RomType.SAMSUNG, "三星 One UI")
        }

        // 8. Meizu (Flyme)
        val meizuModel = prop("ro.meizu.product.model")
        if (mfg == "meizu" || brd == "meizu" || dsp.contains("flyme", ignoreCase = true) || meizuModel.isNotEmpty()) {
            return buildProfile(RomType.MEIZU, "魅族 Flyme")
        }

        // 9. Generic / Google Pixel
        val displayName = if (mfg == "google" || brd == "google") "Google Pixel" else "Android 系统"
        return buildProfile(RomType.GENERIC, displayName)
    }

    private fun buildProfile(type: RomType, displayName: String): RomProfile {
        return when (type) {
            RomType.XIAOMI -> RomProfile(
                type = type,
                displayName = displayName,
                requiresAutostartStep = true,
                restrictedSettingsDesc = RESTRICTED_SETTINGS_DESC,
                autostartTitle = "自启动管理",
                autostartDesc = "打开 TimeTrace「自启动」开关后勾选下方确认",
                autostartCheckboxLabel = "我已在系统中开启自启动",
                batteryTitle = "省电策略「无限制」与多任务加锁",
                batteryDesc = "关闭电池优化并在省电策略选择「无限制」，随后在多任务界面长按 TimeTrace 卡片点击锁图标"
            )

            RomType.HUAWEI -> RomProfile(
                type = type,
                displayName = displayName,
                requiresAutostartStep = true,
                restrictedSettingsDesc = RESTRICTED_SETTINGS_DESC,
                autostartTitle = "应用启动管理",
                autostartDesc = "关闭 TimeTrace「自动管理」，手动开启允许自启动、关联启动与后台活动后勾选确认",
                autostartCheckboxLabel = "我已在应用启动管理中开启手动管理",
                batteryTitle = "关闭电池优化与多任务加锁",
                batteryDesc = "关闭电池优化后，在多任务界面下滑 TimeTrace 卡片进行加锁防清理"
            )

            RomType.HONOR -> RomProfile(
                type = type,
                displayName = displayName,
                requiresAutostartStep = true,
                restrictedSettingsDesc = RESTRICTED_SETTINGS_DESC,
                autostartTitle = "应用启动管理",
                autostartDesc = "关闭 TimeTrace「自动管理」，手动开启允许自启动与后台活动后勾选确认",
                autostartCheckboxLabel = "我已在应用启动管理中开启手动管理",
                batteryTitle = "关闭电池优化与多任务加锁",
                batteryDesc = "关闭电池优化后，在多任务界面下滑 TimeTrace 卡片进行加锁防清理"
            )

            RomType.OPPO_COLOROS -> RomProfile(
                type = type,
                displayName = displayName,
                requiresAutostartStep = true,
                restrictedSettingsDesc = RESTRICTED_SETTINGS_DESC,
                autostartTitle = "自启动与后台运行管理",
                autostartDesc = "在应用管理 / 耗电管理中开启「允许自启动」与「允许完全后台行为」后勾选确认",
                autostartCheckboxLabel = "我已允许自启动与后台运行",
                batteryTitle = "关闭电池优化与多任务加锁",
                batteryDesc = "关闭电池优化后，在多任务界面点击 TimeTrace 卡片右上角菜单选择「锁定」"
            )

            RomType.VIVO -> RomProfile(
                type = type,
                displayName = displayName,
                requiresAutostartStep = true,
                restrictedSettingsDesc = RESTRICTED_SETTINGS_DESC,
                autostartTitle = "自启动与后台高耗电",
                autostartDesc = "开启 TimeTrace「自启动」并允许「后台高耗电」后勾选下方确认",
                autostartCheckboxLabel = "我已开启自启动并允许后台高耗电",
                batteryTitle = "关闭电池优化与多任务加锁",
                batteryDesc = "关闭电池优化后，在多任务界面下滑 TimeTrace 卡片或通过右上角菜单锁定"
            )

            RomType.MEIZU -> RomProfile(
                type = type,
                displayName = displayName,
                requiresAutostartStep = true,
                restrictedSettingsDesc = RESTRICTED_SETTINGS_DESC,
                autostartTitle = "后台运行与自启动管理",
                autostartDesc = "在权限 / 后台管理中将 TimeTrace 设为「保持后台运行」后勾选确认",
                autostartCheckboxLabel = "我已设置保持后台运行",
                batteryTitle = "关闭电池优化与多任务加锁",
                batteryDesc = "关闭电池优化后，在多任务界面锁定 TimeTrace 卡片防止被一键清理"
            )

            RomType.SAMSUNG -> RomProfile(
                type = type,
                displayName = displayName,
                requiresAutostartStep = false,
                restrictedSettingsDesc = RESTRICTED_SETTINGS_DESC,
                autostartTitle = "",
                autostartDesc = "",
                autostartCheckboxLabel = "",
                batteryTitle = "电池「不受限制」与防休眠",
                batteryDesc = "将电池使用设为「不受限制」，并在设备维护 / 智能管理器中避免将 TimeTrace 加入休眠，必要时在多任务中锁定应用"
            )

            RomType.GENERIC -> RomProfile(
                type = type,
                displayName = displayName,
                requiresAutostartStep = false,
                restrictedSettingsDesc = RESTRICTED_SETTINGS_DESC,
                autostartTitle = "",
                autostartDesc = "",
                autostartCheckboxLabel = "",
                batteryTitle = "关闭电池优化（不受限制）",
                batteryDesc = "将 TimeTrace 设为「不受限制」以防后台被杀；若当前系统自带省电/自启动管家，请一并放行并在多任务中锁定"
            )
        }
    }

    private fun getSystemProperty(key: String): String {
        return runCatching {
            val clazz = Class.forName("android.os.SystemProperties")
            val method = clazz.getMethod("get", String::class.java, String::class.java)
            (method.invoke(null, key, "") as? String).orEmpty()
        }.getOrDefault("")
    }

    private val XIAOMI_BRANDS = setOf("xiaomi", "redmi", "poco", "blackshark")
    private val OPLUS_BRANDS = setOf("oppo", "realme", "oneplus")
    private val VIVO_BRANDS = setOf("vivo", "iqoo")
}
