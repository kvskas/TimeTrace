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
    }
}
