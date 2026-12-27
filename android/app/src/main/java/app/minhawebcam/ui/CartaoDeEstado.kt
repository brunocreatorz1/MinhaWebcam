package app.minhawebcam.ui

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.SystemClock
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.activity.ComponentActivity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.repeatOnLifecycle
import app.minhawebcam.R
import app.minhawebcam.rede.Computador
import app.minhawebcam.rede.procurarComputadores
import kotlinx.coroutines.delay

private const val INTERVALO_DE_BUSCA = 2000L
private const val ESQUECER_DEPOIS_DE = 10_000L

/** A partir do Android 17 o app precisa pedir para usar a rede local. */
private const val ANDROID_17 = 37

/** Cartao de baixo: mostra se ha computadores por perto. */
@Composable
fun CartaoDeEstado() {
    val contexto = LocalContext.current
    fun temPermissao() = Build.VERSION.SDK_INT < ANDROID_17 ||
        contexto.checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) ==
        PackageManager.PERMISSION_GRANTED

    var permitido by remember { mutableStateOf(temPermissao()) }
    val pedido = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { permitido = it }
    val computadores = if (permitido) buscaContinua() else emptyList()

    Card(Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                // Verde quando ha um PC por perto, amarelo enquanto procura.
                val cor = if (computadores.isEmpty()) Color(0xFFFFC107) else Color(0xFF4CAF50)
                Box(
                    Modifier
                        .size(10.dp)
                        .background(cor, CircleShape),
                )
                Spacer(Modifier.width(8.dp))
                Text(
                    text = stringResource(R.string.aguardando),
                    style = MaterialTheme.typography.titleMedium,
                )
            }

            if (!permitido) {
                Text(stringResource(R.string.sem_permissao_rede))
                Button(
                    onClick = { pedido.launch(Manifest.permission.ACCESS_LOCAL_NETWORK) },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.permitir_rede))
                }
            } else if (computadores.isEmpty()) {
                Text(stringResource(R.string.procurando))
                Text(
                    text = stringResource(R.string.checklist),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            } else {
                Text(stringResource(R.string.encontrados))
                for (computador in computadores) {
                    Text(
                        text = "${computador.nome}  •  ${computador.ip}",
                        style = MaterialTheme.typography.titleSmall,
                        color = MaterialTheme.colorScheme.primary,
                    )
                }
            }

            // Desligado ate a leitura do QR Code existir.
            Button(
                onClick = {},
                enabled = false,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(R.string.escanear_qr))
            }
        }
    }
}

/** Procura de tempos em tempos, somente com o app visivel. */
@Composable
private fun buscaContinua(): List<Computador> {
    var lista by remember { mutableStateOf(emptyList<Computador>()) }
    val ciclo = (LocalActivity.current as? ComponentActivity)?.lifecycle
    if (LocalInspectionMode.current || ciclo == null) return lista

    LaunchedEffect(ciclo) {
        ciclo.repeatOnLifecycle(Lifecycle.State.STARTED) {
            val vistos = LinkedHashMap<Computador, Long>()
            while (true) {
                val achados = procurarComputadores()
                val agora = SystemClock.elapsedRealtime()
                achados.forEach { vistos[it] = agora }
                // Uma resposta perdida nao faz o PC sumir na hora.
                vistos.values.removeAll { agora - it > ESQUECER_DEPOIS_DE }
                lista = vistos.keys.toList()
                delay(INTERVALO_DE_BUSCA)
            }
        }
    }
    return lista
}
