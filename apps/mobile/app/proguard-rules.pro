# UniFFI / JNA call into the native library by reflection and JNI names
-keep class com.sun.jna.** { *; }
-keep class uniffi.** { *; }
-keepclassmembers class * extends com.sun.jna.* { public *; }
-dontwarn java.awt.**
