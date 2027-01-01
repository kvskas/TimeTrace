package com.timetrace.companion.sync

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PairingUriParserTest {

    @Test
    fun parsesValidPairingUriWithEncodedName() {
        val uri = "timetrace://pair?v=1&host=192.168.31.102&port=47832&token=abc_123-XYZ&name=%E6%88%91%E7%9A%84%20PC"
        val parsed = PairingUriParser.parse(uri)!!
        assertEquals(1, parsed.protocolVersion)
        assertEquals("192.168.31.102", parsed.host)
        assertEquals(47832, parsed.port)
        assertEquals("abc_123-XYZ", parsed.token)
        assertEquals("我的 PC", parsed.pcName)
    }

    @Test
    fun rejectsInvalidPairingUris() {
        assertNull(PairingUriParser.parse(""))
        assertNull(PairingUriParser.parse("https://example.com?host=1.2.3.4&port=47832&token=abc"))
        assertNull(PairingUriParser.parse("timetrace://pair?v=2&host=192.168.1.1&port=47832&token=abc"))
        assertNull(PairingUriParser.parse("timetrace://pair?v=1&host=192.168.1.1&port=99999&token=abc"))
        assertNull(PairingUriParser.parse("timetrace://pair?v=1&host=192.168.1.1&port=47832"))
        // Public IP, domains, and URL injection strings must be rejected
        assertNull(PairingUriParser.parse("timetrace://pair?v=1&host=8.8.8.8&port=47832&token=abc"))
        assertNull(PairingUriParser.parse("timetrace://pair?v=1&host=example.com&port=47832&token=abc"))
        assertNull(PairingUriParser.parse("timetrace://pair?v=1&host=localhost&port=47832&token=abc"))
        assertNull(PairingUriParser.parse("timetrace://pair?v=1&host=192.168.1.1%40evil.com&port=47832&token=abc"))
        assertNull(PairingUriParser.parse("timetrace://pair?v=1&host=192.168.1.1%3Fa%3D1&port=47832&token=abc"))
        assertNull(PairingUriParser.parse("timetrace://pair?v=1&host=192.168.1.1%23frag&port=47832&token=abc"))
    }

    @Test
    fun validatesLanAndLoopbackHostsStrictly() {
        assertEquals("10.0.0.5", LanAddressValidator.normalizeAndValidateHost("10.0.0.5"))
        assertEquals("172.16.1.2", LanAddressValidator.normalizeAndValidateHost("172.16.1.2"))
        assertEquals("192.168.31.102", LanAddressValidator.normalizeAndValidateHost("192.168.31.102"))
        assertEquals("169.254.1.2", LanAddressValidator.normalizeAndValidateHost("169.254.1.2"))
        assertEquals("127.0.0.1", LanAddressValidator.normalizeAndValidateHost("127.0.0.1"))
        assertEquals("::1", LanAddressValidator.normalizeAndValidateHost("::1"))
        assertEquals("::1", LanAddressValidator.normalizeAndValidateHost("[::1]"))
        assertEquals("fd00::1", LanAddressValidator.normalizeAndValidateHost("FD00::1"))
        assertEquals("fe80::1", LanAddressValidator.normalizeAndValidateHost("fe80::1"))

        assertNull(LanAddressValidator.normalizeAndValidateHost("172.32.0.1"))
        assertNull(LanAddressValidator.normalizeAndValidateHost("8.8.8.8"))
        assertNull(LanAddressValidator.normalizeAndValidateHost("2001:4860:4860::8888"))
        assertNull(LanAddressValidator.normalizeAndValidateHost("http://192.168.1.1"))
        assertNull(LanAddressValidator.normalizeAndValidateHost("192.168.1.1/api"))
        assertNull(LanAddressValidator.normalizeAndValidateHost("192.168.1.1@evil.com"))
    }

    @Test
    fun syncClientRejectsPublicAndInjectedHostsWithoutNetwork() = kotlinx.coroutines.runBlocking {
        val client = SyncClient()
        assertEquals(true, client.ping("8.8.8.8", 47832, "tok").isFailure)
        assertEquals(true, client.ping("192.168.1.1@evil.com", 47832, "tok").isFailure)
        assertEquals(true, client.ping("example.com", 47832, "tok").isFailure)
    }
}
