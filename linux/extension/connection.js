import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

// The daemon is the only peer and never opens a listening socket. Check the
// PID as well as the UID before sending any clipboard or application data.
export class Connection {
    constructor(path, receive, closed, home) {
        this.receive = receive;
        this.closed = closed;
        this.cancel = new Gio.Cancellable();
        this.queue = [];
        this.listener = new Gio.SocketListener();
        this.file = GLib.get_user_runtime_dir() + '/smooth-' + GLib.uuid_string_random().slice(0, 12);
        const addr = Gio.UnixSocketAddress.new(this.file);
        this.listener.add_address(addr, Gio.SocketType.STREAM, Gio.SocketProtocol.DEFAULT, null);
        const launcher = new Gio.SubprocessLauncher({ flags: Gio.SubprocessFlags.NONE });
        launcher.setenv('SMOOTH_NATIVE_TYPE', '1', true);
        if (home) launcher.setenv('SMOOTH_HOME', home, true);
        this.proc = launcher.spawnv([path + '/smoothd', '--connect', this.file]);
        const pid = Number(this.proc.get_identifier());
        this.pid = pid;
        this.proc.wait_async(this.cancel, () => {
            if (!this.cancel.is_cancelled()) closed();
        });
        this.listener.accept_async(this.cancel, (listener, result) => {
            if (this.cancel.is_cancelled()) return;
            const [connection] = listener.accept_finish(result);
            const cred = connection.get_socket().get_credentials();
            if (cred.get_unix_pid() !== pid || !cred.is_same_user(new Gio.Credentials())) {
                connection.close(null);
                closed();
                return;
            }
            listener.close();
            GLib.unlink(this.file);
            this.conn = connection;
            this.input = new Gio.DataInputStream({ base_stream: connection.get_input_stream() });
            this.output = connection.get_output_stream();
            this.read();
            this.flush();
        });
    }
    send(event) {
        this.queue.push(event);
        this.flush();
    }
    flush() {
        if (!this.output || !this.queue.length || this.busy || this.bytes || this.cancel.is_cancelled())
            return;
        this.busy = true;
        this.bytes = new GLib.Bytes(new TextEncoder().encode(JSON.stringify(this.queue.splice(0)) + '\n'));
        this.write();
    }
    write() {
        this.output.write_bytes_async(this.bytes, GLib.PRIORITY_DEFAULT, this.cancel, (out, result) => {
            if (this.cancel.is_cancelled()) return;
            try {
                const count = out.write_bytes_finish(result);
                if (count <= 0) throw Error('Closed socket');
                if (count < this.bytes.get_size()) {
                    this.bytes = GLib.Bytes.new_from_bytes(this.bytes, count, this.bytes.get_size() - count);
                    this.write();
                    return;
                }
            } catch (e) {
                this.closed();
                return;
            }
            this.bytes = null;
            this.flush();
        });
    }
    read() {
        this.input.read_line_async(GLib.PRIORITY_DEFAULT, this.cancel, (input, res) => {
            if (this.cancel.is_cancelled()) return;
            let data;
            try {
                const [line] = input.read_line_finish_utf8(res);
                if (!line) {
                    this.closed();
                    return;
                }
                data = JSON.parse(line);
            } catch (e) {
                this.closed();
                return;
            }
            try {
                if (data.error) console.error('Smooth daemon:', data.error);
                else this.receive(data);
            } finally {
                if (!data.push) {
                    this.busy = false;
                    this.flush();
                }
                if (!this.cancel.is_cancelled()) this.read();
            }
        });
    }
    destroy() {
        this.cancel.cancel();
        this.listener.close();
        GLib.unlink(this.file);
        this.conn?.close(null);
        if (!this.conn && this.proc) this.proc.force_exit();
    }
}
