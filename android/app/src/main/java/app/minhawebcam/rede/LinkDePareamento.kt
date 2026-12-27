package app.minhawebcam.rede

private const val INICIO = "minhawebcam://pair?"
private val HEXADECIMAL_64 = Regex("[0-9a-f]{64}")

// So numeros: assim o app nunca consulta nomes na internet por causa de um QR.
private val IP_LOCAL = Regex(
    """(10(\.\d{1,3}){3}|192\.168(\.\d{1,3}){2}|172\.(1[6-9]|2\d|3[01])(\.\d{1,3}){2})""",
)

/** Conteudo do QR Code mostrado pelo PC (protocol/README.md, secao 4). */
data class LinkDePareamento(
    val enderecos: List<String>,
    val porta: Int,
    val impressao: String,
    val codigo: String,
) {
    companion object {
        /** `null` se nao for um QR Code do MinhaWebcam. */
        fun ler(texto: String): LinkDePareamento? {
            if (texto.length > 500 || !texto.startsWith(INICIO)) return null
            val parametros = texto.removePrefix(INICIO).split('&').map {
                it.substringBefore('=') to it.substringAfter('=', "")
            }
            fun unico(nome: String) = parametros.singleOrNull { it.first == nome }?.second

            val porta = unico("port")?.toIntOrNull()
            val impressao = unico("fp")
            val codigo = unico("token")
            val enderecos = parametros
                .filter { it.first == "host" && IP_LOCAL.matches(it.second) }
                .map { it.second }
                .take(3)
            if (unico("v") != "1" || porta == null || porta !in 1..65535) return null
            if (impressao == null || !HEXADECIMAL_64.matches(impressao)) return null
            if (codigo == null || !HEXADECIMAL_64.matches(codigo)) return null
            if (enderecos.isEmpty()) return null
            return LinkDePareamento(enderecos, porta, impressao, codigo)
        }
    }
}
