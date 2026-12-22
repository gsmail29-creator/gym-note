use std::net::SocketAddr;

#[tokio::main]
async fn main() {
    // Initialize SQLite (creates gym-note.db if it doesn't exist) and build the router
    let app = gym_note::create_app("gym-note.db").expect("Failed to initialize database");

    let addr = SocketAddr::from(([0, 0, 0, 0], 3000));
    println!("Listening on http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
