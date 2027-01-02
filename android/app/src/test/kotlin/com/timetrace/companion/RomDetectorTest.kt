package com.timetrace.companion

import com.timetrace.companion.system.RomDetector
import com.timetrace.companion.system.RomProfile
import com.timetrace.companion.system.RomType
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RomDetectorTest {

    @Test
    fun detectsXiaomiHyperOsAndMiuiAndRedmiFallback() {
        val hyperOs = RomDetector.detect(
            manufacturer = "Xiaomi",
            brand = "Xiaomi",
            getProp = { key -> if (key == "ro.mi.os.version.name") "OS2.0.1" else "" }
        )
        assertEquals(RomType.XIAOMI, hyperOs.type)
        assertEquals("小米澎湃 OS", hyperOs.displayName)
        assertTrue(hyperOs.requiresAutostartStep)

        val miui = RomDetector.detect(
            manufacturer = "Xiaomi",
            brand = "Redmi",
            getProp = { key -> if (key == "ro.miui.ui.version.name") "V14" else "" }
        )
        assertEquals(RomType.XIAOMI, miui.type)
        assertEquals("小米 MIUI", miui.displayName)
        assertTrue(miui.requiresAutostartStep)

        val redmiFallback = RomDetector.detect(
            manufacturer = "Xiaomi",
            brand = "Redmi"
        )
        assertEquals(RomType.XIAOMI, redmiFallback.type)
        assertEquals("小米系统", redmiFallback.displayName)
        assertTrue(redmiFallback.requiresAutostartStep)
    }

    @Test
    fun detectsHonorMagicOsBeforeHuaweiEmui() {
        val honorWithEmui = RomDetector.detect(
            manufacturer = "HONOR",
            brand = "HONOR",
            getProp = { key ->
                when (key) {
                    "ro.build.version.magic" -> "8.0"
                    "ro.build.version.emui" -> "EmotionUI_13.0"
                    else -> ""
                }
            }
        )
        assertEquals(RomType.HONOR, honorWithEmui.type)
        assertEquals("荣耀 MagicOS", honorWithEmui.displayName)
        assertTrue(honorWithEmui.requiresAutostartStep)
        assertNoXiaomiCopy(honorWithEmui)
    }

    @Test
    fun detectsHuaweiHarmonyOsAndEmui() {
        val harmony = RomDetector.detect(
            manufacturer = "HUAWEI",
            brand = "HUAWEI",
            getProp = { key -> if (key == "hw_sc.build.platform.version") "4.2.0" else "" }
        )
        assertEquals(RomType.HUAWEI, harmony.type)
        assertEquals("华为 HarmonyOS", harmony.displayName)
        assertTrue(harmony.requiresAutostartStep)
        assertNoXiaomiCopy(harmony)

        val emui = RomDetector.detect(
            manufacturer = "HUAWEI",
            brand = "HUAWEI",
            getProp = { key -> if (key == "ro.build.version.emui") "EmotionUI_12.0" else "" }
        )
        assertEquals(RomType.HUAWEI, emui.type)
        assertEquals("华为 EMUI", emui.displayName)
        assertTrue(emui.requiresAutostartStep)
        assertNoXiaomiCopy(emui)
    }

    @Test
    fun detectsOppoRealmeOnePlusColorOsAndLegacyOxygenOs() {
        val oppo = RomDetector.detect(
            manufacturer = "OPPO",
            brand = "OPPO",
            getProp = { key -> if (key == "ro.build.version.oplusrom") "V14.0.0" else "" }
        )
        assertEquals(RomType.OPPO_COLOROS, oppo.type)
        assertEquals("OPPO ColorOS", oppo.displayName)
        assertTrue(oppo.requiresAutostartStep)
        assertNoXiaomiCopy(oppo)

        val realme = RomDetector.detect(
            manufacturer = "realme",
            brand = "realme",
            getProp = { key -> if (key == "ro.build.version.oplusrom") "V14.0.0" else "" }
        )
        assertEquals(RomType.OPPO_COLOROS, realme.type)
        assertEquals("realme UI", realme.displayName)
        assertTrue(realme.requiresAutostartStep)
        assertNoXiaomiCopy(realme)

        val onePlusColorOs = RomDetector.detect(
            manufacturer = "OnePlus",
            brand = "OnePlus",
            getProp = { key -> if (key == "ro.build.version.oplusrom") "V14.1.0" else "" }
        )
        assertEquals(RomType.OPPO_COLOROS, onePlusColorOs.type)
        assertEquals("一加 ColorOS", onePlusColorOs.displayName)
        assertTrue(onePlusColorOs.requiresAutostartStep)
        assertNoXiaomiCopy(onePlusColorOs)

        val onePlusOxygen = RomDetector.detect(
            manufacturer = "OnePlus",
            brand = "OnePlus",
            getProp = { key -> if (key == "ro.oxygen.version") "11.0.5" else "" }
        )
        assertEquals(RomType.GENERIC, onePlusOxygen.type)
        assertEquals("OnePlus OxygenOS", onePlusOxygen.displayName)
        assertFalse(onePlusOxygen.requiresAutostartStep)
        assertNoXiaomiCopy(onePlusOxygen)
    }

    @Test
    fun detectsVivoOriginOsFuntouchOsAndIqoo() {
        val originOs = RomDetector.detect(
            manufacturer = "vivo",
            brand = "vivo",
            getProp = { key -> if (key == "ro.vivo.os.build.display.id") "OriginOS 4" else "" }
        )
        assertEquals(RomType.VIVO, originOs.type)
        assertEquals("vivo OriginOS", originOs.displayName)
        assertTrue(originOs.requiresAutostartStep)
        assertNoXiaomiCopy(originOs)

        val funtouch = RomDetector.detect(
            manufacturer = "vivo",
            brand = "vivo",
            display = "Funtouch OS 14"
        )
        assertEquals(RomType.VIVO, funtouch.type)
        assertEquals("vivo FuntouchOS", funtouch.displayName)
        assertTrue(funtouch.requiresAutostartStep)
        assertNoXiaomiCopy(funtouch)

        val iqoo = RomDetector.detect(
            manufacturer = "vivo",
            brand = "iQOO"
        )
        assertEquals(RomType.VIVO, iqoo.type)
        assertEquals("iQOO OriginOS", iqoo.displayName)
        assertTrue(iqoo.requiresAutostartStep)
        assertNoXiaomiCopy(iqoo)
    }

    @Test
    fun detectsSamsungMeizuPixelAndGeneric() {
        val samsung = RomDetector.detect(manufacturer = "samsung", brand = "samsung")
        assertEquals(RomType.SAMSUNG, samsung.type)
        assertEquals("三星 One UI", samsung.displayName)
        assertFalse(samsung.requiresAutostartStep)
        assertNoXiaomiCopy(samsung)

        val meizu = RomDetector.detect(
            manufacturer = "Meizu",
            brand = "Meizu",
            display = "Flyme 10.5.0.0A"
        )
        assertEquals(RomType.MEIZU, meizu.type)
        assertEquals("魅族 Flyme", meizu.displayName)
        assertTrue(meizu.requiresAutostartStep)
        assertNoXiaomiCopy(meizu)

        val pixel = RomDetector.detect(manufacturer = "Google", brand = "google")
        assertEquals(RomType.GENERIC, pixel.type)
        assertEquals("Google Pixel", pixel.displayName)
        assertFalse(pixel.requiresAutostartStep)
        assertNoXiaomiCopy(pixel)

        val generic = RomDetector.detect(manufacturer = "Sony", brand = "Sony")
        assertEquals(RomType.GENERIC, generic.type)
        assertEquals("Android 系统", generic.displayName)
        assertFalse(generic.requiresAutostartStep)
        assertNoXiaomiCopy(generic)
    }

    private fun assertNoXiaomiCopy(profile: RomProfile) {
        val fields = listOf(
            profile.displayName,
            profile.restrictedSettingsDesc,
            profile.autostartTitle,
            profile.autostartDesc,
            profile.autostartCheckboxLabel,
            profile.batteryTitle,
            profile.batteryDesc
        )
        for (text in fields) {
            assertFalse("Unexpected MIUI mention in $profile", text.contains("MIUI", ignoreCase = true))
            assertFalse("Unexpected 小米 mention in $profile", text.contains("小米"))
        }
    }
}
