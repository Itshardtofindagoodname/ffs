// Everything between the phone and a computer: certificates, finding it, pairing, and the ports on this phone that lead
// there. The rest of the app does not know how a computer is reached.

package dev.ffs.remote

import android.annotation.SuppressLint
import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.provider.Settings
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.MessageDigest
import java.security.Principal
import java.security.PrivateKey
import java.security.SecureRandom
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLEngine
import javax.net.ssl.SSLSocket
import javax.net.ssl.X509ExtendedKeyManager
import javax.net.ssl.X509ExtendedTrustManager
import kotlin.concurrent.thread

const val PORT = 47333

fun ByteArray.hex() = joinToString("") { "%02x".format(it) }
fun sha256(bytes: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(bytes)

/** A paired computer. It is known by its certificate, `place` is only where it was the last time. */
data class Pc(val id: String, val name: String, val place: String, val seen: Long)

/** What the QR code of a computer says. */
class Invitation(val id: String, val code: String, val places: List<String>) {
    companion object {
        fun parse(text: String): Invitation? {
            val parts = text.trim().split(":", limit = 6)
            if (parts.size != 6 || parts[0] != "ffs-remote" || parts[1] != "1") return null
            val print = runCatching { java.util.Base64.getUrlDecoder().decode(parts[2]) }.getOrNull()
            val port = parts[4].toIntOrNull()?.takeIf { it in 1..65535 }
            if (print?.size != 32 || parts[3].isEmpty() || port == null) return null
            return Invitation(print.hex(), parts[3], parts[5].split(",").filter { it.isNotEmpty() }.map { "$it:$port" })
        }
    }
}

/** An address as someone types it, with the usual port if there is none. */
fun place(typed: String): Pair<String, Int>? {
    val text = typed.trim().removePrefix("http://").removePrefix("https://").trimEnd('/')
    val (host, port) = if (text.count { it == ':' } == 1) text.split(":") else listOf(text, "$PORT")
    val number = port.toIntOrNull()?.takeIf { it in 1..65535 } ?: return null
    return if (host.isEmpty() || host.any { it.isWhitespace() }) null else host to number
}

/** The digits that both sides show, made of both certificates. */
fun check(pc: ByteArray, phone: ByteArray): String {
    val both = sha256("ffs remote".toByteArray() + pc + phone)
    val number = both.take(4).fold(0L) { sum, byte -> sum * 256 + (byte.toInt() and 0xff) } % 1_000_000
    return "%03d %03d".format(number / 1000, number % 1000)
}

/** The computer answered, but it does not know this phone, or not any more. */
class Unknown : IOException("This computer does not know this phone. Pair it again.")

/** Accepts one certificate and nothing else. The handshake proves that the other side has its key. */
class OnlyThis(private val id: String) : X509ExtendedTrustManager() {
    private fun check(chain: Array<out X509Certificate>?) {
        val print = chain?.firstOrNull()?.let { sha256(it.encoded).hex() }
        if (print != id) throw CertificateException("This is another computer.")
    }

    override fun checkServerTrusted(chain: Array<out X509Certificate>?, type: String?) = check(chain)
    override fun checkServerTrusted(chain: Array<out X509Certificate>?, type: String?, socket: Socket?) = check(chain)
    override fun checkServerTrusted(chain: Array<out X509Certificate>?, type: String?, engine: SSLEngine?) = check(chain)
    override fun checkClientTrusted(chain: Array<out X509Certificate>?, type: String?) = throw CertificateException()
    override fun checkClientTrusted(chain: Array<out X509Certificate>?, type: String?, socket: Socket?) = throw CertificateException()
    override fun checkClientTrusted(chain: Array<out X509Certificate>?, type: String?, engine: SSLEngine?) = throw CertificateException()
    override fun getAcceptedIssuers() = emptyArray<X509Certificate>()
}

private class OurKey(private val key: PrivateKey, private val chain: Array<X509Certificate>) : X509ExtendedKeyManager() {
    override fun chooseClientAlias(types: Array<out String>?, issuers: Array<out Principal>?, socket: Socket?) = "ffs"
    override fun chooseEngineClientAlias(types: Array<out String>?, issuers: Array<out Principal>?, engine: SSLEngine?) = "ffs"
    override fun getClientAliases(type: String?, issuers: Array<out Principal>?) = arrayOf("ffs")
    override fun getCertificateChain(alias: String?) = chain
    override fun getPrivateKey(alias: String?) = key
    override fun chooseServerAlias(type: String?, issuers: Array<out Principal>?, socket: Socket?) = null
    override fun getServerAliases(type: String?, issuers: Array<out Principal>?) = null
}

@SuppressLint("StaticFieldLeak") // It is the context of the app.
object Link {
    private lateinit var context: Context
    private val contexts = ConcurrentHashMap<String, SSLContext>()

    /** Where computers are right now, by their certificates. */
    private val found = ConcurrentHashMap<String, String>()

    /** Wi-Fi and cable. Android prefers mobile data while a Wi-Fi has no internet, but the computer is not there. */
    private val networks = ConcurrentHashMap.newKeySet<Network>()
    private val resolver = Executors.newSingleThreadExecutor()
    private var looking: NsdManager.DiscoveryListener? = null

    fun start(any: Context) {
        if (::context.isInitialized) return
        context = any.applicationContext
        val connectivity = context.getSystemService(ConnectivityManager::class.java)
        for (kind in listOf(NetworkCapabilities.TRANSPORT_WIFI, NetworkCapabilities.TRANSPORT_ETHERNET)) {
            val request = NetworkRequest.Builder().removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                .addTransportType(kind).build()
            connectivity.registerNetworkCallback(request, object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    networks += network
                    found.clear()
                }

                override fun onLost(network: Network) {
                    networks -= network
                }
            })
        }
    }

    // Certificates

    private val ours by lazy {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        if (!store.containsAlias("ffs")) {
            val digests = arrayOf(KeyProperties.DIGEST_NONE, KeyProperties.DIGEST_SHA256, KeyProperties.DIGEST_SHA384, KeyProperties.DIGEST_SHA512)
            val about = KeyGenParameterSpec.Builder("ffs", KeyProperties.PURPOSE_SIGN).setDigests(*digests).build()
            KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, "AndroidKeyStore").apply { initialize(about) }.generateKeyPair()
        }
        store.getKey("ffs", null) as PrivateKey to store.getCertificate("ffs") as X509Certificate
    }

    private fun factory(id: String) = contexts.getOrPut(id) {
        val (key, certificate) = ours
        SSLContext.getInstance("TLSv1.3").apply { init(arrayOf(OurKey(key, arrayOf(certificate))), arrayOf(OnlyThis(id)), null) }
    }.socketFactory

    // Finding

    /** While a screen needs it. Phones that keep looking use more power. */
    @Synchronized
    fun look(on: Boolean) {
        val nsd = context.getSystemService(NsdManager::class.java) ?: return
        looking?.let { runCatching { nsd.stopServiceDiscovery(it) } }
        looking = null
        if (!on) return
        val listener = object : NsdManager.DiscoveryListener {
            override fun onServiceFound(service: NsdServiceInfo) {
                resolver.execute { resolve(nsd, service) }
            }

            override fun onServiceLost(service: NsdServiceInfo) {}
            override fun onDiscoveryStarted(type: String) {}
            override fun onDiscoveryStopped(type: String) {}
            override fun onStartDiscoveryFailed(type: String, error: Int) {}
            override fun onStopDiscoveryFailed(type: String, error: Int) {}
        }
        looking = listener
        runCatching { nsd.discoverServices("_ffs-remote._tcp", NsdManager.PROTOCOL_DNS_SD, listener) }
    }

    /** One after the other, because older phones cannot do more at once. */
    @Suppress("DEPRECATION")
    private fun resolve(nsd: NsdManager, service: NsdServiceInfo) {
        val done = java.util.concurrent.CountDownLatch(1)
        runCatching {
            nsd.resolveService(service, object : NsdManager.ResolveListener {
                override fun onServiceResolved(about: NsdServiceInfo) {
                    val id = about.attributes["id"]?.toString(Charsets.UTF_8)
                    val host = about.host?.hostAddress
                    // Anyone can say this. Only the certificate decides, later.
                    if (id != null && host != null) found[id] = "$host/${about.port}"
                    done.countDown()
                }

                override fun onResolveFailed(about: NsdServiceInfo, error: Int) = done.countDown()
            })
            done.await(5, java.util.concurrent.TimeUnit.SECONDS)
        }
    }

    // Connecting

    private fun open(id: String, host: String, port: Int, line: String): SSLSocket {
        var last: Exception? = null
        for (network in networks.toList() + null) {
            val plain = Socket()
            try {
                network?.bindSocket(plain)
                val address = network?.getByName(host) ?: InetAddress.getByName(host)
                plain.connect(InetSocketAddress(address, port), 1500)
                plain.tcpNoDelay = true
                plain.keepAlive = true
                plain.soTimeout = 8000
                val socket = factory(id).createSocket(plain, "ffs", port, true) as SSLSocket
                socket.enabledProtocols = arrayOf("TLSv1.3")
                socket.startHandshake()
                socket.outputStream.write("$line\n".toByteArray())
                return socket
            } catch (e: Exception) {
                runCatching { plain.close() }
                last = e
            }
        }
        throw IOException(last?.message, last)
    }

    /** To wherever the computer is now. The first line says what the connection is for. */
    private fun connect(id: String, places: List<String>, line: String): Pair<SSLSocket, String> {
        var last: Exception = IOException("There is no address")
        for (one in (listOfNotNull(found[id]) + places).distinct()) {
            // Discovery may find an IPv6 address, which has colons itself.
            val (host, port) = if ('/' in one) one.split('/').let { it[0] to it[1].toInt() } else place(one) ?: continue
            try {
                return open(id, host, port, line) to one
            } catch (e: Exception) {
                last = e
            }
        }
        throw last
    }

    private fun InputStream.line(): String? {
        val bytes = java.io.ByteArrayOutputStream()
        while (true) {
            when (val byte = read()) {
                -1 -> return null
                '\n'.code -> return bytes.toString("UTF-8")
                else -> if (bytes.size() < 8192) bytes.write(byte) else return null
            }
        }
    }

    /** Asks for the first time. The user has to allow it at the computer, `waiting` gets the digits to compare. */
    fun pair(invitation: Invitation, places: List<String>, waiting: (String) -> Unit): Pc {
        val name = Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL
        val asked = JSONObject().put("code", invitation.code).put("name", name)
        val (socket, place) = connect(invitation.id, places, "pair\n$asked")
        socket.use {
            it.soTimeout = 150_000
            var answer = it.inputStream.line() ?: throw IOException("The computer hung up.")
            if (answer == "wait") {
                waiting(check(sha256(it.session.peerCertificates[0].encoded), sha256(ours.second.encoded)))
                answer = it.inputStream.line() ?: throw IOException("The computer hung up.")
            }
            val said = JSONObject(answer)
            if (said.has("error")) throw IOException(said.getString("error"))
            return Pc(invitation.id, said.getString("name"), place, System.currentTimeMillis()).also(::save)
        }
    }

    /** Whether it is there and still knows us. */
    fun greet(pc: Pc): Pc {
        val (socket, place) = connect(pc.id, listOf(pc.place), "hello")
        socket.use {
            val answer = it.inputStream.line()
            if (answer == "unknown") throw Unknown()
            val name = JSONObject(answer ?: throw IOException("The computer hung up.")).getString("name")
            // It may have been removed in the meantime.
            return Pc(pc.id, name, place, System.currentTimeMillis()).also { now -> if (saved().any { it.id == pc.id }) save(now) }
        }
    }

    /** A file for another app on the phone. */
    fun fetch(pc: Pc, path: String, name: String): File {
        val folder = File(context.cacheDir, "open").apply { deleteRecursively(); mkdirs() }
        val file = File(folder, name.replace(Regex("[/\\\\\\p{Cntrl}]"), "_").trimStart('.').ifEmpty { "file" })
        val (socket, _) = connect(pc.id, listOf(pc.place), "file $path")
        socket.use {
            val head = it.inputStream.line() ?: throw IOException("The computer hung up.")
            val size = head.toLongOrNull() ?: throw IOException(head.removePrefix("no "))
            if (size > folder.usableSpace) throw IOException("There is not enough space on this phone.")
            file.outputStream().use { out -> it.inputStream.copyTo(out, 64 * 1024) }
            if (file.length() != size) throw IOException("The connection was lost.")
        }
        return file
    }

    // Ports on this phone

    /** Listens on this phone only, and carries every connection to the computer. */
    class Door(private val pc: Pc, wanted: Int, private val line: String, private val answers: Boolean) {
        private val server = try {
            ServerSocket(wanted, 50, HERE)
        } catch (_: IOException) {
            ServerSocket(0, 50, HERE)
        }
        private val open = ConcurrentHashMap.newKeySet<Socket>()
        val port get() = server.localPort

        init {
            thread(name = "door", isDaemon = true) {
                while (!server.isClosed) {
                    val near = try {
                        server.accept()
                    } catch (_: IOException) {
                        continue
                    }
                    thread(name = "carry", isDaemon = true) { carry(near) }
                }
            }
        }

        private fun carry(near: Socket) {
            open += near
            var far: SSLSocket? = null
            try {
                far = connect(pc.id, listOf(pc.place), line).first
                open += far
                if (answers && far.inputStream.line() != "ok") return
                far.soTimeout = 0
                if (server.isClosed) return
                val out = far
                thread(name = "carry out", isDaemon = true) {
                    runCatching { near.inputStream.copyTo(out.outputStream, 32 * 1024) }
                    // TLS sockets cannot be half closed here, so the end of one direction is the end.
                    runCatching { out.close() }
                }
                far.inputStream.copyTo(near.outputStream, 32 * 1024)
            } catch (_: IOException) {
                // The page sees that its connection has ended, and tries again.
            } finally {
                for (socket in listOfNotNull(near, far)) {
                    open -= socket
                    runCatching { socket.close() }
                }
            }
        }

        fun close() {
            runCatching { server.close() }
            open.toList().forEach { socket -> thread { runCatching { socket.close() } } }
        }
    }

    private val HERE: InetAddress = InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1))

    fun secret() = ByteArray(32).also { SecureRandom().nextBytes(it) }.hex()

    /** For the app itself. Every request has to bring the secret, or other apps on this phone could use it. */
    fun web(pc: Pc, secret: String) = Door(pc, 0, "web $secret", false)

    /** To the same port of the computer. */
    fun tunnel(pc: Pc, port: Int) = Door(pc, port, "tunnel $port", true)

    // Saved computers

    private val store get() = context.getSharedPreferences("computers", Context.MODE_PRIVATE)

    @Synchronized
    fun saved(): List<Pc> {
        val all = JSONArray(store.getString("all", "[]"))
        return (0 until all.length()).map { all.getJSONObject(it) }.map {
            Pc(it.getString("id"), it.getString("name"), it.getString("place"), it.getLong("seen"))
        }
    }

    @Synchronized
    fun save(pc: Pc) = write(saved().toMutableList().apply {
        val at = indexOfFirst { it.id == pc.id }
        if (at < 0) add(pc) else set(at, pc)
    })

    @Synchronized
    fun forget(pc: Pc) = write(saved().filter { it.id != pc.id })

    private fun write(all: List<Pc>) {
        val json = JSONArray(all.map { JSONObject().put("id", it.id).put("name", it.name).put("place", it.place).put("seen", it.seen) })
        store.edit().putString("all", json.toString()).apply()
    }
}
