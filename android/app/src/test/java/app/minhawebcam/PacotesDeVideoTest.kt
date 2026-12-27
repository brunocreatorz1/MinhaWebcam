package app.minhawebcam

import app.minhawebcam.video.PacotesDeVideo
import java.security.MessageDigest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PacotesDeVideoTest {
    private fun novo() = PacotesDeVideo(ByteArray(32) { 7 }, 42)

    /** Mesmo resultado do teste `igual_ao_app_android`, em Rust. */
    @Test
    fun igualAoPc() {
        val emissor = novo()
        val dados = ByteArray(2500) { it.toByte() }
        val tudo = emissor.dividir(dados, true, 123_456)!! +
            emissor.dividir("oi".toByteArray(), false, 156_789)!!
        val resumo = MessageDigest.getInstance("SHA-256")
        tudo.forEach { resumo.update(it) }

        assertEquals(4, tudo.size)
        assertTrue(tudo.all { it.size <= 1200 })
        assertEquals(
            "7c455a8058a4d49d8b1d033455918bbde20a667520d863e57e6c4ff6add9b57d",
            resumo.digest().joinToString("") { "%02x".format(it) },
        )
    }

    @Test
    fun recusaQuadroVazioOuGrandeDemais() {
        assertNull(novo().dividir(ByteArray(0), false, 0))
        assertNull(novo().dividir(ByteArray(1148 * 2048 + 1), false, 0))
    }
}
