# Keep Kotlinx Serialization generated serializers & @Serializable enums (CRIT-2)
-keepattributes *Annotation*, InnerClasses
-dontnote kotlinx.serialization.AnnotationsKt
-keepclassmembers class kotlinx.serialization.json.** {
    *** Companion;
}
-keepclasseswithmembers class kotlinx.serialization.json.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keep,includedescriptorclasses class com.tadpole.oversight.**$$serializer { *; }
-keepclassmembers class com.tadpole.oversight.** {
    *** Companion;
}
-keepclasseswithmembers class com.tadpole.oversight.** {
    kotlinx.serialization.KSerializer serializer(...);
}
-keepclassmembers enum com.tadpole.oversight.** { *; }

# Keep BouncyCastle Ed25519 provider & reflective EdEC$Mappings registration (CRIT-2)
-keep class org.bouncycastle.jce.provider.BouncyCastleProvider { *; }
-keep class org.bouncycastle.jcajce.provider.asymmetric.EdEC { *; }
-keep class org.bouncycastle.jcajce.provider.asymmetric.EdEC$* { *; }
-keep class org.bouncycastle.jcajce.provider.asymmetric.edec.** { *; }
-dontwarn org.bouncycastle.**

# Ktor / OkHttp reflective helpers
-dontwarn io.ktor.**
-dontwarn okhttp3.**
-dontwarn okio.**
