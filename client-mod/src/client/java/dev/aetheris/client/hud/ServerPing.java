package dev.aetheris.client.hud;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import net.minecraft.SharedConstants;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ServerData;
import net.minecraft.client.multiplayer.resolver.ResolvedServerAddress;
import net.minecraft.client.multiplayer.resolver.ServerAddress;
import net.minecraft.client.multiplayer.resolver.ServerNameResolver;

import java.io.BufferedInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.util.Optional;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Server List Ping client for the Ping and Server Stats HUD widgets.
 *
 * <p>The widgets used to read the local player's tab-list entry ({@code PlayerInfo.getLatency()})
 * and count {@code getOnlinePlayers()}. Many servers never send latency updates for the local
 * player (so the ping sat at 0-1 ms) and only list a subset of players in the tab list (so the
 * count was not the server's population). This class asks the server itself: on a background
 * thread it runs the same status handshake the multiplayer server list uses (handshake with next
 * state = status, status request, then a ping/pong for a clean round-trip time), resolves the
 * address exactly like a normal connect (including DNS SRV records), and keeps the latest result.
 * It polls every {@value #REFRESH_INTERVAL_MS} ms while connected to a multiplayer server and
 * clears itself on disconnect or when the server changes.</p>
 */
public final class ServerPing {
    /** One successful status query. {@code playersOnline} is -1 when the server hides its count. */
    public record Result(int pingMs, int playersOnline) {}

    private static final long REFRESH_INTERVAL_MS = 5_000L;
    private static final int CONNECT_TIMEOUT_MS = 3_000;
    private static final int READ_TIMEOUT_MS = 3_000;
    private static final int MAX_JSON_BYTES = 4 * 1024 * 1024;

    private static final ExecutorService WORKER = Executors.newSingleThreadExecutor(runnable -> {
        Thread thread = new Thread(runnable, "aetheris-server-ping");
        thread.setDaemon(true);
        return thread;
    });
    private static final AtomicBoolean IN_FLIGHT = new AtomicBoolean(false);

    /** Server ip the current state belongs to; null while not on a multiplayer server. */
    private static volatile String watchedAddress;
    private static volatile Result result;
    /** Bumped on every reset so a query for the previous server cannot publish a stale result. */
    private static volatile long generation;
    private static long lastAttemptMillis;

    private ServerPing() {}

    /** Polls the server behind the current connection; call once per client tick. */
    public static void tick(Minecraft client) {
        String address = serverAddress(client);
        if (address == null) {
            if (watchedAddress != null) {
                clear();
            }
            return;
        }
        if (!address.equals(watchedAddress)) {
            clear();
            watchedAddress = address;
        }
        long now = System.currentTimeMillis();
        if (now - lastAttemptMillis < REFRESH_INTERVAL_MS || !IN_FLIGHT.compareAndSet(false, true)) {
            return;
        }
        lastAttemptMillis = now;
        long requestGeneration = generation;
        WORKER.execute(() -> {
            try {
                Result fresh = query(address);
                if (requestGeneration == generation) {
                    result = fresh;
                }
            } catch (IOException | RuntimeException ignored) {
                // Keep the previous result (or none): the widgets fall back to the local estimate.
            } finally {
                IN_FLIGHT.set(false);
            }
        });
    }

    /** Ping in ms from the latest server status, or -1 while no status has been received. */
    public static int pingMs() {
        Result current = result;
        return current == null ? -1 : current.pingMs();
    }

    /** Players online according to the server's status, or -1 while unknown or hidden. */
    public static int playersOnline() {
        Result current = result;
        return current == null ? -1 : current.playersOnline();
    }

    private static void clear() {
        generation++;
        watchedAddress = null;
        result = null;
        lastAttemptMillis = 0L;
    }

    private static String serverAddress(Minecraft client) {
        if (client == null || client.player == null || client.getConnection() == null
                || client.hasSingleplayerServer()) {
            return null;
        }
        ServerData server = client.getCurrentServer();
        if (server == null || server.ip == null || server.ip.isBlank()) {
            return null;
        }
        return server.ip;
    }

    /** Runs one status + ping exchange with {@code ip} (host or host:port, as typed in the server list). */
    private static Result query(String ip) throws IOException {
        ServerAddress address = ServerAddress.parseString(ip);
        String host = address.getHost();
        if (host == null || host.isBlank()) {
            throw new IOException("Invalid server address: " + ip);
        }
        Optional<ResolvedServerAddress> resolved = ServerNameResolver.DEFAULT.resolveAddress(address);
        if (resolved.isEmpty()) {
            throw new IOException("Could not resolve " + ip);
        }
        ResolvedServerAddress target = resolved.get();
        try (Socket socket = new Socket()) {
            socket.connect(target.asInetSocketAddress(), CONNECT_TIMEOUT_MS);
            socket.setSoTimeout(READ_TIMEOUT_MS);
            socket.setTcpNoDelay(true);
            OutputStream out = socket.getOutputStream();
            DataInputStream in = new DataInputStream(new BufferedInputStream(socket.getInputStream()));

            // Handshake (next state = 1, status), then a status request.
            ByteArrayOutputStream handshake = new ByteArrayOutputStream();
            DataOutputStream handshakeData = new DataOutputStream(handshake);
            handshakeData.writeByte(0x00); // packet id: handshake
            writeVarInt(handshakeData, SharedConstants.getProtocolVersion());
            writeString(handshakeData, host);
            handshakeData.writeShort(target.getPort() & 0xFFFF);
            writeVarInt(handshakeData, 1);
            writePacket(out, handshake.toByteArray());
            writePacket(out, new byte[] {0x00});
            out.flush();

            long statusSent = System.nanoTime();
            int length = readVarInt(in);
            if (length <= 0 || length > MAX_JSON_BYTES) {
                throw new IOException("Bad status packet length: " + length);
            }
            int packetId = readVarInt(in);
            if (packetId != 0x00) {
                throw new IOException("Unexpected status packet id: " + packetId);
            }
            int jsonLength = readVarInt(in);
            if (jsonLength < 0 || jsonLength > MAX_JSON_BYTES) {
                throw new IOException("Bad status json length: " + jsonLength);
            }
            byte[] jsonBytes = new byte[jsonLength];
            in.readFully(jsonBytes);
            long statusRttNanos = System.nanoTime() - statusSent;
            int playersOnline = parsePlayersOnline(new String(jsonBytes, StandardCharsets.UTF_8));

            // A ping/pong round trip on the same connection gives a cleaner latency than the
            // status response, which also includes the server building the JSON.
            int pingMs;
            try {
                ByteArrayOutputStream ping = new ByteArrayOutputStream(9);
                DataOutputStream pingData = new DataOutputStream(ping);
                pingData.writeByte(0x01);
                long payload = System.nanoTime();
                pingData.writeLong(payload);
                long pingSent = System.nanoTime();
                writePacket(out, ping.toByteArray());
                out.flush();
                int pongLength = readVarInt(in);
                if (pongLength != 9) {
                    throw new IOException("Bad pong length: " + pongLength);
                }
                int pongId = readVarInt(in);
                long echo = in.readLong();
                if (pongId != 0x01 || echo != payload) {
                    throw new IOException("Bad pong packet");
                }
                pingMs = toMillis(System.nanoTime() - pingSent);
            } catch (IOException pongFailed) {
                pingMs = toMillis(statusRttNanos);
            }
            return new Result(pingMs, playersOnline);
        }
    }

    /** Reads {@code players.online} from the status JSON; -1 when the field is missing. */
    private static int parsePlayersOnline(String json) throws IOException {
        try {
            JsonElement root = JsonParser.parseString(json);
            if (!root.isJsonObject()) {
                throw new IOException("Status response is not a JSON object");
            }
            JsonObject object = root.getAsJsonObject();
            JsonElement players = object.get("players");
            if (players == null || !players.isJsonObject()) {
                return -1;
            }
            JsonElement online = players.getAsJsonObject().get("online");
            if (online == null || !online.isJsonPrimitive()) {
                return -1;
            }
            return online.getAsInt();
        } catch (RuntimeException malformed) {
            throw new IOException("Malformed status json", malformed);
        }
    }

    private static void writePacket(OutputStream out, byte[] payload) throws IOException {
        writeVarInt(out, payload.length);
        out.write(payload);
    }

    private static void writeString(OutputStream out, String value) throws IOException {
        byte[] bytes = value.getBytes(StandardCharsets.UTF_8);
        writeVarInt(out, bytes.length);
        out.write(bytes);
    }

    private static void writeVarInt(OutputStream out, int value) throws IOException {
        while ((value & ~0x7F) != 0) {
            out.write((value & 0x7F) | 0x80);
            value >>>= 7;
        }
        out.write(value);
    }

    private static int readVarInt(InputStream in) throws IOException {
        int value = 0;
        for (int position = 0; position < 5; position++) {
            int current = in.read();
            if (current < 0) {
                throw new IOException("Unexpected end of stream");
            }
            value |= (current & 0x7F) << (position * 7);
            if ((current & 0x80) == 0) {
                return value;
            }
        }
        throw new IOException("VarInt too big");
    }

    private static int toMillis(long nanos) {
        return (int) Math.max(1L, Math.round(nanos / 1_000_000.0));
    }
}
