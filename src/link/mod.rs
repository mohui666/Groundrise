mod socket;
mod vault;
use crate::core::{
    protocol::{ENDPOINT, MODEL, TRANSCRIBE},
    transport::{Kind, MAX_LINE, Packet},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::HashMap,
    io::{BufRead, Read, Write},
    sync::Arc,
};
use tokio::{sync::mpsc, task::JoinHandle};
use zeroize::Zeroizing;

fn emit(packet: &Packet) -> Result<()> {
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, packet)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}
async fn serve(access: vault::Access) -> Result<()> {
    vault::parent()?;
    let key = Arc::new(vault::load(access)?);
    emit(&Packet::new(
        Kind::Profile,
        "",
        serde_json::json!({"url":ENDPOINT,"model":MODEL}).to_string(),
    ))?;
    let (out, mut output) = mpsc::channel::<Packet>(96);
    let (input, mut commands) = mpsc::channel::<Packet>(16);
    // A blocking stdio reader is deliberately outside the Tokio pool. The
    // helper can exit immediately when its parent closes the pipe.
    std::thread::Builder::new()
        .name("gr-stdin".into())
        .spawn(move || {
            let mut reader = std::io::stdin().lock();
            loop {
                let mut line = Vec::new();
                if !matches!(
                    (&mut reader).take(MAX_LINE).read_until(b'\n', &mut line),
                    Ok(1..)
                ) || line.last() != Some(&b'\n')
                {
                    break;
                }
                let Ok(msg) = serde_json::from_slice::<Packet>(&line) else {
                    break;
                };
                if input.blocking_send(msg).is_err() {
                    break;
                }
            }
        })?;
    let mut sockets = HashMap::<String, (mpsc::Sender<String>, JoinHandle<()>)>::new();
    loop {
        tokio::select! {
            Some(packet)=output.recv()=>{emit(&packet)?;}
            command=commands.recv()=>{
                let Some(cmd)=command else{break};
                ensure!(!cmd.channel.is_empty()&&cmd.channel.len()<=64,"实时通道无效。");
                let id=cmd.channel;
                match cmd.kind{
                    Kind::Open=>{
                        sockets.retain(|_,(_,task)|!task.is_finished());
                        ensure!(sockets.len()<3&&!sockets.contains_key(&id),"无法再开启实时通道。");
                        let (tx,rx)=mpsc::channel(4);
                        let (copy,key,events)=(id.clone(),key.clone(),out.clone());
                        let task=tokio::spawn(async move{
                            if let Err(e)=socket::run(key,copy.clone(),cmd.body,rx,events.clone()).await{
                                drop(events.send(Packet::new(socket::error_kind(&e),copy,e.to_string())).await);
                            }
                        });
                        sockets.insert(id,(tx,task));
                    }
                    Kind::Send=>{
                        if let Some((tx,_))=sockets.get(&id)&&tx.try_send(cmd.body).is_err(){
                            emit(&Packet::new(Kind::Network,id,"实时连接已断开。"))?;
                        }
                    }
                    Kind::Close=>if let Some((_,task))=sockets.remove(&id){task.abort();},
                    _=>bail!("未知的内部消息。"),
                }
            }
        }
    }
    for (_, (_, handle)) in sockets {
        handle.abort();
    }
    Ok(())
}
fn read_input() -> Result<vault::Secret> {
    let mut input = Zeroizing::new(String::new());
    std::io::stdin()
        .take(2050)
        .read_to_string(&mut input)
        .context("未能读取 API Key。")?;
    vault::validate(&input)?;
    Ok(input)
}
async fn command(cmd: &str) -> Result<()> {
    let info = match cmd {
        "--serve" => return serve(vault::Access::Quiet).await,
        "--authorize-session" => return serve(vault::Access::Interactive).await,
        "setup" | "login" | "--test-input" | "--save-input" => {
            let secret = if matches!(cmd, "setup" | "login") {
                Zeroizing::new(rpassword::prompt_password("OpenAI API Key（输入隐藏） ")?)
            } else {
                vault::parent()?;
                read_input()?
            };
            let key = secret.trim();
            vault::validate(key)?;
            socket::verify(key).await?;
            if cmd == "--test-input" {
                "实时模型和实时听写已连接，未保存。"
            } else {
                vault::save(key)?;
                "API 已验证并保存。"
            }
        }
        "connect" => {
            drop(vault::load(vault::Access::Interactive)?);
            "系统凭据已连接。"
        }
        "status" => {
            drop(vault::load(vault::Access::Quiet)?);
            "API 已配置。"
        }
        "test" => {
            let key = vault::load(vault::Access::Quiet)?;
            socket::verify(&key).await?;
            println!("已连接 {MODEL} 和 {TRANSCRIBE}。");
            return Ok(());
        }
        "logout" => {
            vault::clear()?;
            "已移除 API 配置。"
        }
        _ => bail!("请使用 Groundrise 设置或 groundrise setup。"),
    };
    println!("{info}");
    Ok(())
}
pub fn start() -> std::process::ExitCode {
    let cmd = std::env::args().nth(1).unwrap_or_default();
    let run = || -> Result<()> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(command(&cmd))
    };
    if let Err(err) = run() {
        if matches!(cmd.as_str(), "--serve" | "--authorize-session") {
            if emit(&Packet::new(Kind::Error, "", err.to_string())).is_err() {
                return std::process::ExitCode::FAILURE;
            }
        } else {
            eprintln!("{err}");
        }
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
