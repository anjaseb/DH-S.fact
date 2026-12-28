package ao.dh.scanner

import android.os.Build
import android.os.Bundle
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import org.json.JSONObject
import java.net.InetSocketAddress
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.X509TrustManager
import kotlin.concurrent.thread

class MainActivity : ComponentActivity() {
    private lateinit var estado: TextView
    private val dados by lazy { getSharedPreferences("pc", MODE_PRIVATE) }

    private val leitor = registerForActivityResult(ScanContract()) { r ->
        val texto = r.contents ?: return@registerForActivityResult
        val convite = runCatching { JSONObject(texto) }.getOrNull()
        if (convite != null && convite.has("cert")) emparelhar(convite) else enviar(texto)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val caixa = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding(48, 96, 48, 48) }
        estado = TextView(this).apply { textSize = 18f }
        estado.text = if (dados.contains("token")) "Ligado ao PC. Pode ler produtos."
            else "No PC, abra Aparelhos > Adicionar dispositivo e leia o código QR."
        val botao = Button(this).apply { text = "Ler código" }
        botao.setOnClickListener {
            leitor.launch(ScanOptions().setPrompt("Aponte para o código").setBeepEnabled(true).setOrientationLocked(false))
        }
        caixa.addView(estado)
        caixa.addView(botao)
        setContentView(caixa)
    }

    private fun emparelhar(c: JSONObject) = emSegundoPlano {
        val pedido = JSONObject().put("codigo", c.getString("codigo")).put("nome", Build.MODEL)
        val r = falar(c.getString("ip"), c.getInt("porta"), c.getString("cert"), pedido)
        dados.edit().putString("token", r.getString("token")).putString("ip", c.getString("ip"))
            .putInt("envio", c.getInt("envio")).putString("cert", c.getString("cert")).apply()
        "Ligado ao PC. Pode ler produtos."
    }

    private fun enviar(produto: String) = emSegundoPlano {
        val token = dados.getString("token", null) ?: error("Primeiro ligue este telemóvel ao PC.")
        val pedido = JSONObject().put("token", token).put("produto", produto)
        falar(dados.getString("ip", "")!!, dados.getInt("envio", 0), dados.getString("cert", "")!!, pedido)
        "Enviado: $produto"
    }

    private fun emSegundoPlano(accao: () -> String) {
        estado.text = "A comunicar com o PC…"
        thread {
            val texto = runCatching(accao).getOrElse { "Falhou: ${it.message}" }
            runOnUiThread { estado.text = texto }
        }
    }

    /** Liga por TLS e só aceita o certificado cuja impressão digital veio no QR. */
    private fun falar(ip: String, porta: Int, impressao: String, pedido: JSONObject): JSONObject {
        val confianca = object : X509TrustManager {
            override fun checkClientTrusted(c: Array<X509Certificate>, t: String) = throw CertificateException()
            override fun checkServerTrusted(c: Array<X509Certificate>, t: String) {
                val resumo = MessageDigest.getInstance("SHA-256").digest(c[0].encoded).joinToString("") { "%02x".format(it) }
                if (resumo != impressao) throw CertificateException("Este não é o PC emparelhado.")
            }
            override fun getAcceptedIssuers() = emptyArray<X509Certificate>()
        }
        val tls = SSLContext.getInstance("TLS").apply { init(null, arrayOf(confianca), null) }
        (tls.socketFactory.createSocket() as SSLSocket).use { s ->
            s.connect(InetSocketAddress(ip, porta), 5000)
            s.soTimeout = 5000
            s.outputStream.write((pedido.toString() + "\n").toByteArray())
            s.outputStream.flush()
            val resposta = JSONObject(s.inputStream.bufferedReader().readLine() ?: error("O PC não respondeu."))
            if (resposta.has("erro")) error(resposta.getString("erro"))
            return resposta
        }
    }
}
