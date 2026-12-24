package dev.ffs.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test
import java.security.cert.CertificateException
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate

class LinkTest {
    @Test
    fun codes() {
        val print = "qlKbSLLHdnhwrgikwa8MFrMIz18lCtFuWO3bscYMXjA"
        val good = Invitation.parse(" ffs-remote:1:$print:abc:47333:192.168.1.2,10.0.0.1\n")!!
        assertEquals(listOf("192.168.1.2:47333", "10.0.0.1:47333"), good.places)
        assertEquals("aa529b48", good.id.take(8))
        assertEquals("abc", good.code)
        for (bad in listOf("", "https://a.b", "ffs-remote:2:$print:abc:47333:1.2.3.4", "ffs-remote:1:short:abc:47333:1.2.3.4", "ffs-remote:1:$print:abc:0:1.2.3.4", "ffs-remote:1:$print::1:1.2.3.4"))
            assertNull(bad, Invitation.parse(bad))
    }

    @Test
    fun typedAddresses() {
        assertEquals("192.168.1.2" to PORT, place(" 192.168.1.2 "))
        assertEquals("10.0.2.2" to 5000, place("http://10.0.2.2:5000/"))
        for (bad in listOf("", "a:b", "a:99999", "my pc")) assertNull(bad, place(bad))
    }

    @Test
    fun onlyOneCertificateIsAccepted() {
        val file = javaClass.getResourceAsStream("/certificate.der")!!.readBytes()
        val certificate = CertificateFactory.getInstance("X.509").generateCertificate(file.inputStream()) as X509Certificate
        OnlyThis(sha256(file).hex()).checkServerTrusted(arrayOf(certificate), "")
        val other = OnlyThis(ByteArray(32).hex())
        assertThrows(CertificateException::class.java) { other.checkServerTrusted(arrayOf(certificate), "") }
        assertThrows(CertificateException::class.java) { other.checkServerTrusted(emptyArray(), "") }
    }

    /** The test of the same name in ffs has the same numbers. */
    @Test
    fun bothSidesShowTheSameDigits() = assertEquals("722 575", check(ByteArray(32) { 1 }, ByteArray(32) { 2 }))
}
