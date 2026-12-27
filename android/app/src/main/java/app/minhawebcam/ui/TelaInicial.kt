package app.minhawebcam.ui

import android.content.res.Configuration
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CenterAlignedTopAppBar
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import app.minhawebcam.R
import app.minhawebcam.ui.theme.MinhaWebcamTheme

/** Tela principal: nome no topo, imagem da camera e estado da conexao. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TelaInicial() {
    Scaffold(
        modifier = Modifier.fillMaxSize(),
        topBar = {
            // A barra ja respeita a barra de status e a camera frontal.
            CenterAlignedTopAppBar(
                title = {
                    Text(stringResource(R.string.app_name), fontWeight = FontWeight.SemiBold)
                },
            )
        },
    ) { margens ->
        // `margens` impede que algo fique atras das barras do sistema.
        val tela = Modifier
            .fillMaxSize()
            .padding(margens)
            .padding(16.dp)
        val deitado =
            LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE
        if (deitado) {
            // Deitado: camera de um lado e estado do outro.
            Row(tela, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                AreaDaCamera(
                    Modifier
                        .weight(1f)
                        .fillMaxHeight(),
                )
                Box(
                    Modifier
                        .weight(1f)
                        .verticalScroll(rememberScrollState()),
                ) {
                    CartaoDeEstado()
                }
            }
        } else {
            Column(tela, verticalArrangement = Arrangement.spacedBy(16.dp)) {
                AreaDaCamera(
                    Modifier
                        .weight(1f)
                        .fillMaxWidth(),
                )
                CartaoDeEstado()
            }
        }
    }
}

@Preview
@Composable
private fun PreviaDaTelaInicial() {
    MinhaWebcamTheme {
        TelaInicial()
    }
}
