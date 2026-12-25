package dev.karyalabs.matty

import android.content.Context
import android.content.Intent
import android.os.Bundle
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

class MainActivity : FlutterActivity() {
    private var shareIn: ShareIn? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        System.loadLibrary("matty_mobile")
        prepareHttps(applicationContext)
        // The link that opened the app is not followed again when Android brings
        // the app back, nor is what was shared.
        val isBack = intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        if (isBack || savedInstanceState != null) intent = Intent(Intent.ACTION_MAIN)
        super.onCreate(savedInstanceState)
    }

    override fun configureFlutterEngine(engine: FlutterEngine) {
        super.configureFlutterEngine(engine)
        shareIn = ShareIn(applicationContext, engine.dartExecutor.binaryMessenger)
            .apply { arrived(intent) }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        shareIn?.arrived(intent)
    }

    /** In crates/matty-mobile/src/android.rs. */
    private external fun prepareHttps(context: Context)
}
