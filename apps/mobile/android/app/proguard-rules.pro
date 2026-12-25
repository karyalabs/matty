# Only Rust calls it, which R8 cannot see.
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
