//! Python virtual environment management.

use std::process::Command;

/// Python virtual environment manager
pub struct VenvManager {
    venv_path: String,
}

impl VenvManager {
    /// Create a new venv manager
    pub fn new(venv_path: impl Into<String>) -> Self {
        Self {
            venv_path: venv_path.into(),
        }
    }

    /// Create venv if it doesn't exist
    pub fn ensure_venv(&self) -> Result<(), VenvError> {
        if !std::path::Path::new(&self.venv_path).exists() {
            tracing::info!(path = %self.venv_path, "Creating Python virtual environment");

            let status = Command::new("python3")
                .args(["-m", "venv", &self.venv_path])
                .status()
                .map_err(|e| VenvError::Creation(e.to_string()))?;

            if !status.success() {
                return Err(VenvError::Creation("venv creation failed".to_string()));
            }
        }
        Ok(())
    }

    /// Install LiteLLM in the venv
    pub fn install_litellm(&self) -> Result<(), VenvError> {
        let pip = self.pip_path();

        tracing::info!("Installing LiteLLM...");
        let status = Command::new(&pip)
            .args(["install", "litellm[proxy]"])
            .status()
            .map_err(|e| VenvError::Installation(e.to_string()))?;

        if !status.success() {
            return Err(VenvError::Installation("pip install failed".to_string()));
        }

        Ok(())
    }

    /// Check if LiteLLM is installed
    pub fn is_litellm_installed(&self) -> bool {
        let python = self.python_path();

        Command::new(&python)
            .args(["-c", "import litellm"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    /// Get python executable path
    pub fn python_path(&self) -> String {
        if cfg!(windows) {
            format!("{}/Scripts/python.exe", self.venv_path)
        } else {
            format!("{}/bin/python", self.venv_path)
        }
    }

    /// Get pip executable path
    pub fn pip_path(&self) -> String {
        if cfg!(windows) {
            format!("{}/Scripts/pip.exe", self.venv_path)
        } else {
            format!("{}/bin/pip", self.venv_path)
        }
    }

    /// Setup venv with LiteLLM (creates venv and installs if needed)
    pub fn setup(&self) -> Result<(), VenvError> {
        self.ensure_venv()?;

        if !self.is_litellm_installed() {
            self.install_litellm()?;
        }

        Ok(())
    }
}

/// Venv errors
#[derive(Debug, thiserror::Error)]
pub enum VenvError {
    #[error("Failed to create venv: {0}")]
    Creation(String),

    #[error("Failed to install package: {0}")]
    Installation(String),
}
