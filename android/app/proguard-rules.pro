# Gson / reflection metadata
-keepattributes Signature
-keepattributes *Annotation*
-keepattributes EnclosingMethod
-keepattributes InnerClasses
-keepattributes RuntimeVisibleAnnotations

-keep class com.google.gson.** { *; }
-keepclassmembers,allowobfuscation class * {
    @com.google.gson.annotations.SerializedName <fields>;
}

# TimeTrace LAN sync DTOs and models
-keep class com.timetrace.companion.sync.** { *; }

# Room entities and database implementations
-keep class com.timetrace.companion.data.db.** { *; }
-keep class * extends androidx.room.RoomDatabase { *; }

# OkHttp / Okio / Coroutines / ZXing
-dontwarn okhttp3.**
-dontwarn okio.**
-dontwarn javax.annotation.**
-dontwarn org.conscrypt.**
-dontwarn org.bouncycastle.**
-dontwarn org.openjsse.**
-keep class com.journeyapps.barcodescanner.** { *; }
-keep class com.google.zxing.** { *; }
