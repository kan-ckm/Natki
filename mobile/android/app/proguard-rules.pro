# The generated bindings are reached by name from the native side
-keep class com.sun.jna.** { *; }
-keep class * extends com.sun.jna.** { *; }
-keep class uniffi.natki_ffi.** { *; }
-dontwarn java.awt.**
# The code is open anyway, and a crash report should still say where it happened
-dontobfuscate
-keepattributes SourceFile,LineNumberTable
