package com.tadpole.oversight

import android.os.Bundle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.MonitorHeart
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Shield
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.ViewModelProvider
import com.tadpole.oversight.ui.health.AgentHealthScreen
import com.tadpole.oversight.ui.health.AgentHealthViewModel
import com.tadpole.oversight.ui.oversight.ApprovalLedgerScreen
import com.tadpole.oversight.ui.oversight.ApprovalViewModel
import com.tadpole.oversight.ui.settings.RemoteSettingsScreen
import com.tadpole.oversight.ui.theme.TadpoleOSTheme

class MainActivity : FragmentActivity() {

    private lateinit var appContainer: AppContainer
    private lateinit var approvalViewModel: ApprovalViewModel
    private lateinit var healthViewModel: AgentHealthViewModel

    override fun onCreate(savedInstanceState: Bundle?) {
        installSplashScreen()
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)

        // CRIT-1: AppContainer is application-scoped so configuration changes (rotation,
        // dark-mode toggle) never close the Ktor HttpClient held by surviving ViewModels.
        appContainer = (application as TadpoleApplication).appContainer
        approvalViewModel = ViewModelProvider(
            this,
            ApprovalViewModel.factory(appContainer.approvalRepository)
        )[ApprovalViewModel::class.java]
        healthViewModel = ViewModelProvider(
            this,
            AgentHealthViewModel.factory(appContainer.approvalRepository)
        )[AgentHealthViewModel::class.java]

        val initialTab = if (appContainer.settingsRepository.isPaired()) 0 else 2

        setContent {
            TadpoleOSTheme {
                MainAppScreen(
                    appContainer = appContainer,
                    approvalViewModel = approvalViewModel,
                    healthViewModel = healthViewModel,
                    initialTab = initialTab
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MainAppScreen(
    appContainer: AppContainer,
    approvalViewModel: ApprovalViewModel,
    healthViewModel: AgentHealthViewModel,
    initialTab: Int = 0
) {
    var selectedTab by rememberSaveable { mutableIntStateOf(initialTab) }

    Scaffold(
        bottomBar = {
            NavigationBar(
                containerColor = MaterialTheme.colorScheme.surface
            ) {
                NavigationBarItem(
                    selected = selectedTab == 0,
                    onClick = { selectedTab = 0 },
                    icon = { Icon(Icons.Default.Shield, contentDescription = "Oversight") },
                    label = { Text("Approval Ledger") }
                )
                NavigationBarItem(
                    selected = selectedTab == 1,
                    onClick = { selectedTab = 1 },
                    icon = { Icon(Icons.Default.MonitorHeart, contentDescription = "Health") },
                    label = { Text("Agent Health") }
                )
                NavigationBarItem(
                    selected = selectedTab == 2,
                    onClick = { selectedTab = 2 },
                    icon = { Icon(Icons.Default.Settings, contentDescription = "Settings") },
                    label = { Text("Remote Setup") }
                )
            }
        }
    ) { innerPadding ->
        Surface(
            modifier = Modifier.padding(innerPadding),
            color = MaterialTheme.colorScheme.background
        ) {
            when (selectedTab) {
                0 -> ApprovalLedgerScreen(
                    viewModel = approvalViewModel,
                    biometricManager = appContainer.biometricSignatureManager,
                    settingsRepository = appContainer.settingsRepository
                )
                1 -> AgentHealthScreen(viewModel = healthViewModel)
                2 -> RemoteSettingsScreen(appContainer = appContainer)
            }
        }
    }
}
