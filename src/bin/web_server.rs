//! Web-based GUI server for Quirin circuit optimizer
//!
//! Run with: cargo run --bin web_server
//! Then open: http://localhost:8080

use actix_web::{web, App, HttpResponse, HttpServer, middleware};
use actix_cors::Cors;
use actix_files::Files;
use serde::{Deserialize, Serialize};
use quirin::*;
use quirin::instrumentation::capture_telemetry;
use quirin::export::build_result;

#[derive(Debug, Deserialize)]
struct OptimizeRequest {
    quirk_json: String,
    iterations: Option<usize>,
}

#[derive(Debug, Serialize)]
struct OptimizeResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<export::OptimizationResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

async fn optimize_circuit_handler(req: web::Json<OptimizeRequest>) -> HttpResponse {
    let iterations = req.iterations.unwrap_or(20);

    // Parse circuit
    let circuit = match parse_quirk_json(&req.quirk_json) {
        Ok(c) => c,
        Err(e) => {
            return HttpResponse::Ok().json(OptimizeResponse {
                success: false,
                result: None,
                error: Some(format!("Parse error: {}", e)),
            });
        }
    };

    // Optimize with telemetry
    let (optimized, telemetry) = capture_telemetry(&circuit, iterations);

    // Build result
    let result = build_result(&circuit, &optimized, telemetry, iterations);

    HttpResponse::Ok().json(OptimizeResponse {
        success: true,
        result: Some(result),
        error: None,
    })
}

async fn health_check() -> HttpResponse {
    HttpResponse::Ok().json(serde_json::json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "service": "Quirin Quantum Circuit Optimizer"
    }))
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    println!("╔══════════════════════════════════════════════════════╗");
    println!("║     Quirin Web GUI - Quantum Circuit Optimizer      ║");
    println!("╚══════════════════════════════════════════════════════╝\n");
    println!("🌐 Starting web server...");
    println!("📡 Server will be available at: http://localhost:8080");
    println!("📄 Open your browser to see the GUI\n");
    println!("Press Ctrl+C to stop the server");
    println!("─────────────────────────────────────────────────────\n");

    HttpServer::new(|| {
        let cors = Cors::permissive();

        App::new()
            .wrap(cors)
            .wrap(middleware::Logger::default())
            .route("/api/optimize", web::post().to(optimize_circuit_handler))
            .route("/api/health", web::get().to(health_check))
            .service(Files::new("/", "./static").index_file("index.html"))
    })
    .bind(("127.0.0.1", 8080))?
    .run()
    .await
}
