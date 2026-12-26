# Its native code finds its classes by name.
-keep class com.awxkee.jxlcoder.** { *; }
# OkHttp names optional TLS providers that are not there.
-dontwarn org.conscrypt.**
-dontwarn org.bouncycastle.**
-dontwarn org.openjsse.**
