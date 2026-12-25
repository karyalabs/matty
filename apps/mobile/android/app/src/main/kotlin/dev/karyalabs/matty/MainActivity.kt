package dev.karyalabs.matty

import android.content.Context
import android.content.Intent
import android.os.Bundle
import io.flutter.embedding.android.FlutterActivity

class MainActivity : FlutterActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        System.loadLibrary("matty_mobile")
        prepareHttps(applicationContext)
        // The link that opened the app is not followed again when Android brings
        // the app back.
        val isBack = intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        if (isBack || savedInstanceState != null) intent.data = null
        super.onCreate(savedInstanceState)
    }

    /** In crates/matty-mobile/src/android.rs. */
    private external fun prepareHttps(context: Context)
}
