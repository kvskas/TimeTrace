package com.timetrace.companion.media

data class PresetMusicPlayer(
    val packageName: String,
    val label: String,
    val defaultEnabled: Boolean = false
)

object MusicWhitelistDefaults {
    val PRESET_PLAYERS: List<PresetMusicPlayer> = listOf(
        PresetMusicPlayer("com.tencent.qqmusic", "QQ音乐", defaultEnabled = true),
        PresetMusicPlayer("com.apple.android.music", "Apple Music", defaultEnabled = true),
        PresetMusicPlayer("com.spotify.music", "Spotify", defaultEnabled = true),
        PresetMusicPlayer("com.netease.cloudmusic", "网易云音乐"),
        PresetMusicPlayer("com.luna.music", "汽水音乐"),
        PresetMusicPlayer("com.kugou.android", "酷狗音乐"),
        PresetMusicPlayer("com.kuwo.player", "酷我音乐"),
        PresetMusicPlayer("com.salt.music", "椒盐音乐"),
        PresetMusicPlayer("com.maxmpz.audioplayer", "Poweramp"),
        PresetMusicPlayer("cn.toside.music.mobile", "LX Music"),
        PresetMusicPlayer("com.miui.player", "小米音乐")
    )

    val DEFAULT_ENABLED_PACKAGES: Set<String> =
        PRESET_PLAYERS.filter { it.defaultEnabled }.map { it.packageName }.toSet()

    val PRESET_PACKAGE_LABELS: Map<String, String> =
        PRESET_PLAYERS.associate { it.packageName to it.label }
}
