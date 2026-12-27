//! Canal de control local. Solo acepta al mismo usuario en este equipo y no
//! permite lanzar programas.

use crate::win::{self, wide};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::FromRawHandle;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::PCWSTR;

const MAX_LINE: usize = 4096;
const MAX_REPLY: u64 = 4 << 20;

pub struct Request {
    pub line: String,
    pub reply: SyncSender<Value>,
}

static QUEUE: Mutex<Vec<Request>> = Mutex::new(Vec::new());

pub fn drain() -> Vec<Request> {
    std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()))
}

fn pipe_name(sid: &str) -> String {
    format!(r"\\.\pipe\tessera-{sid}")
}

/// Arranca el servidor. Falla si otro proceso ya ocupa el nombre.
pub fn serve(notify: isize) -> Result<(), String> {
    let sid = win::user_sid().map_err(|e| e.message())?;
    let name = wide(&pipe_name(&sid));
    let first = create(&name, &sid, true).map_err(|e| e.message())?;
    let first = first.0 as isize;
    let body = move || {
        let mut next = Some(HANDLE(first as _));
        loop {
            let Some(pipe) = next.take().or_else(|| create(&name, &sid, false).ok()) else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            if let Err(e) = unsafe { ConnectNamedPipe(pipe, None) }
                && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
            {
                // Casi siempre es que quien llamaba ya se ha ido: el mismo sirve para el siguiente.
                if e.code() != ERROR_NO_DATA.to_hresult() {
                    std::thread::sleep(Duration::from_millis(100));
                }
                let _ = unsafe { DisconnectNamedPipe(pipe) };
                next = Some(pipe);
                continue;
            }
            // Antes de atender a este ya espera otro. Si se cerrara el único que hay, el canal no
            // existiría por un momento y a otros les parecería que Tessera no está abierta.
            next = create(&name, &sid, false).ok();
            // Un cliente que se quede callado no debe bloquear a los demás.
            let raw = pipe.0 as isize;
            let spawned = std::thread::Builder::new()
                .name("control".into())
                .stack_size(128 * 1024)
                .spawn(move || handle(raw, notify));
            if spawned.is_err() {
                let _ = unsafe { CloseHandle(pipe) };
            }
        }
    };
    std::thread::Builder::new().name("canal".into()).stack_size(128 * 1024).spawn(body).map_err(|e| e.to_string())?;
    Ok(())
}

fn create(name: &[u16], sid: &str, first: bool) -> windows::core::Result<HANDLE> {
    unsafe {
        // Acceso solo para el usuario actual, sin heredar permisos de nadie más.
        let sddl = wide(&format!("D:P(A;;GA;;;{sid})"));
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(PCWSTR(sddl.as_ptr()), SDDL_REVISION_1, &mut sd, None)?;
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: FALSE,
        };
        let mode = if first { PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE } else { PIPE_ACCESS_DUPLEX };
        let h = CreateNamedPipeW(
            PCWSTR(name.as_ptr()),
            mode,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            8,
            4096,
            4096,
            0,
            Some(&sa),
        );
        let err = windows::core::Error::from_thread();
        LocalFree(Some(HLOCAL(sd.0)));
        if h.is_invalid() { Err(err) } else { Ok(h) }
    }
}

fn read_line(mut r: impl Read) -> Option<String> {
    let mut out = Vec::new();
    let mut buf = [0u8; 256];
    loop {
        let n = r.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        out.extend_from_slice(&buf[..n]);
        if let Some(end) = out.iter().position(|b| *b == b'\n') {
            out.truncate(end);
            return String::from_utf8(out).ok();
        }
        if out.len() > MAX_LINE {
            return None;
        }
    }
}

fn handle(raw: isize, notify: isize) {
    // SAFETY: este hilo es el único dueño del manejador.
    let mut pipe = unsafe { std::fs::File::from_raw_handle(raw as _) };
    let Some(line) = read_line(&mut pipe) else { return };
    let (tx, rx): (_, Receiver<Value>) = sync_channel(1);
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push(Request { line, reply: tx });
    let _ = unsafe { PostMessageW(Some(crate::win::hwnd(notify)), crate::app::WM_IPC, WPARAM(0), LPARAM(0)) };
    let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| json!({"error": "Tessera no responde"}));
    let _ = pipe.write_all(reply.to_string().as_bytes());
    let _ = pipe.flush();
}

fn connect() -> std::io::Result<std::fs::File> {
    let sid = win::user_sid().map_err(std::io::Error::other)?;
    let open = || {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            // Quien atienda el canal no puede hacerse pasar por este usuario.
            .security_qos_flags(SECURITY_IDENTIFICATION.0)
            .open(pipe_name(&sid))
    };
    let mut last = open();
    for _ in 0..20 {
        match &last {
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => {
                std::thread::sleep(Duration::from_millis(25));
                last = open();
            }
            _ => break,
        }
    }
    last
}

pub fn available() -> bool {
    match connect() {
        Ok(_) => true,
        Err(e) => e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32),
    }
}

pub fn request(line: &str) -> Result<Value, String> {
    if line.contains('\n') || line.len() > MAX_LINE {
        return Err("orden no válida".into());
    }
    let mut pipe = connect().map_err(|_| "Tessera no está en ejecución".to_string())?;
    pipe.write_all(format!("{line}\n").as_bytes()).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    // Al cerrar el servidor su extremo, Windows lo comunica como error y no como
    // fin de archivo; lo recibido hasta entonces es la respuesta completa.
    let _ = (&mut pipe).take(MAX_REPLY).read_to_end(&mut buf);
    serde_json::from_slice(&buf).map_err(|_| "respuesta incompleta de Tessera".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn siempre_hay_alguien_al_otro_lado() {
        serve(0).unwrap();
        std::thread::spawn(|| {
            loop {
                for r in drain() {
                    let _ = r.reply.send(json!({ "data": r.line }));
                }
                std::thread::yield_now();
            }
        });
        for n in 0..300 {
            // Quien se conecta y se va sin decir nada tampoco deja a los demás sin nadie.
            if n % 2 == 0 {
                assert!(available(), "a la {n}");
            }
            let line = format!("orden {n}");
            assert_eq!(request(&line), Ok(json!({ "data": line })), "a la {n}");
        }
    }
}
