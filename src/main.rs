use std::net::SocketAddr;
use std::path::Path;

#[tokio::main]
async fn main() {
    let db_path = std::env::var("GYM_NOTE_DB").unwrap_or_else(|_| "gym-note.db".to_string());
    let port: u16 = std::env::var("GYM_NOTE_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3000);

    let web_dir = std::env::var("GYM_NOTE_WEB_DIR").ok().or_else(|| {
        if Path::new("web/dist/index.html").exists() {
            Some("web/dist".to_string())
        } else {
            None
        }
    });

    // Initialize SQLite (creates gym-note.db if it doesn't exist) and build the router
    let app = gym_note::create_app_with_web(&db_path, web_dir.as_deref())
        .expect("Failed to initialize database");

    if let Some(ref dir) = web_dir {
        println!("Serving frontend from {}", dir);
    }

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    println!("Listening on http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
        .await
        .unwrap();
}
