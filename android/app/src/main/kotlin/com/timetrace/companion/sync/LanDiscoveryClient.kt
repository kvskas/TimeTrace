package com.timetrace.companion.sync

import com.google.gson.Gson
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import java.net.SocketTimeoutException

class LanDiscoveryClient(
    private val gson: Gson = Gson()
) {
    suspend fun discover(timeoutMs: Long = 1800L): List<DiscoveredPc> = withContext(Dispatchers.IO) {
        val results = LinkedHashMap<String, DiscoveredPc>()
        var socket: DatagramSocket? = null
        try {
            socket = DatagramSocket()
            socket.broadcast = true
            socket.soTimeout = 350

            val payload = PROBE_MAGIC.toByteArray(Charsets.UTF_8)
            val targets = collectBroadcastTargets()
            for (target in targets) {
                runCatching {
                    val packet = DatagramPacket(payload, payload.size, target, DISCOVERY_UDP_PORT)
                    socket.send(packet)
                }
            }

            var deadline = System.currentTimeMillis() + timeoutMs
            var gotFirstValidReply = false
            val buf = ByteArray(4096)
            while (System.currentTimeMillis() < deadline) {
                val remaining = deadline - System.currentTimeMillis()
                if (remaining <= 0L) break
                socket.soTimeout = remaining.coerceIn(1L, 350L).toInt()
                try {
                    val incoming = DatagramPacket(buf, buf.size)
                    socket.receive(incoming)
                    val json = String(incoming.data, incoming.offset, incoming.length, Charsets.UTF_8).trim()
                    val reply = runCatching { gson.fromJson(json, DiscoveryReply::class.java) }.getOrNull()
                        ?: continue
                    if (reply.magic != REPLY_MAGIC || reply.protocolVersion != 1 || reply.port !in 1..65535) {
                        continue
                    }
                    val senderIp = incoming.address?.hostAddress?.takeIf { it.isNotBlank() }
                    val candidateIps = LinkedHashSet<String>()
                    if (senderIp != null) candidateIps.add(senderIp)
                    reply.lanIps.map { it.trim() }.filter { it.isNotEmpty() }.forEach { candidateIps.add(it) }
                    val key = "${reply.hostName}:${reply.port}"
                    val existing = results[key]
                    if (existing == null) {
                        results[key] = DiscoveredPc(
                            hostName = reply.hostName.ifBlank { senderIp ?: "TimeTrace PC" },
                            port = reply.port,
                            candidateIps = candidateIps.toList()
                        )
                    } else {
                        results[key] = existing.copy(
                            candidateIps = (existing.candidateIps + candidateIps).distinct()
                        )
                    }
                    if (!gotFirstValidReply) {
                        gotFirstValidReply = true
                        deadline = minOf(deadline, System.currentTimeMillis() + POST_FIRST_REPLY_WINDOW_MS)
                    }
                } catch (_: SocketTimeoutException) {
                    // Continue polling until deadline.
                } catch (_: Exception) {
                    break
                }
            }
        } catch (_: Exception) {
            // Return whatever was discovered.
        } finally {
            runCatching { socket?.close() }
        }
        results.values.toList()
    }

    private fun collectBroadcastTargets(): Set<InetAddress> {
        val targets = LinkedHashSet<InetAddress>()
        runCatching { targets.add(InetAddress.getByName("255.255.255.255")) }
        runCatching {
            val interfaces = NetworkInterface.getNetworkInterfaces() ?: return@runCatching
            while (interfaces.hasMoreElements()) {
                val nif = interfaces.nextElement()
                if (!nif.isUp || nif.isLoopback) continue
                for (ifAddr in nif.interfaceAddresses) {
                    val broadcast = ifAddr.broadcast
                    if (broadcast is Inet4Address) {
                        targets.add(broadcast)
                    }
                }
            }
        }
        return targets
    }

    companion object {
        const val DISCOVERY_UDP_PORT = 47833
        const val PROBE_MAGIC = "TIMETRACE_DISCOVER_V1"
        const val REPLY_MAGIC = "TIMETRACE_HERE_V1"
        private const val POST_FIRST_REPLY_WINDOW_MS = 350L
    }
}
