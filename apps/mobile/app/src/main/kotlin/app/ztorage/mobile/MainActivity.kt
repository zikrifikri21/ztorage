package app.ztorage.mobile

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import app.ztorage.mobile.ui.ZtorageApp
import app.ztorage.mobile.ui.theme.ZtorageTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent { ZtorageTheme { ZtorageApp() } }
    }
}
