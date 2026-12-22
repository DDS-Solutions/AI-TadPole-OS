package com.tadpole.oversight

import android.app.Application

class TadpoleApplication : Application() {
    val appContainer: AppContainer by lazy { AppContainer(this) }
}
