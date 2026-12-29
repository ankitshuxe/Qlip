#!/usr/bin/env bash
set -euo pipefail

REPO="ankitshuxe/Qlip-LLM"
INSTALL_DIR="/usr/local/bin"
BIN_NAME="qlip"

OS="$(uname -s | tr '[:upper:]' '[:lower:]')"
ARCH="$(uname -m)"

case "$OS" in
  linux)
    case "$ARCH" in
      x86_64|amd64) ASSET="qlip-linux-x86_64.tar.gz" ;;
      aarch64|arm64) ASSET="qlip-linux-aarch64.tar.gz" ;;
      *) echo "Unsupported Linux architecture: $ARCH"; exit 1 ;;
    esac
    ;;
  darwin)
    case "$ARCH" in
      arm64|aarch64) ASSET="qlip-macos-arm64.tar.gz" ;;
      x86_64) ASSET="qlip-macos-x86_64.tar.gz" ;;
      *) echo "Unsupported macOS architecture: $ARCH"; exit 1 ;;
    esac
    ;;
  *)
    echo "Unsupported OS: $OS. On Windows, download qlip-windows-x86_64.zip and run install.bat."
    exit 1
    ;;
esac

echo "Downloading Qlip (${ASSET})..."
URL="https://github.com/${REPO}/releases/latest/download/${ASSET}"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

if command -v curl >/dev/null 2>&1; then
  curl -fsSL "$URL" -o "${TMP_DIR}/${ASSET}"
elif command -v wget >/dev/null 2>&1; then
  wget -qO "${TMP_DIR}/${ASSET}" "$URL"
else
  echo "Error: curl or wget is required."
  exit 1
fi

tar -xzf "${TMP_DIR}/${ASSET}" -C "$TMP_DIR"
chmod +x "${TMP_DIR}/${BIN_NAME}"

if [ -w "$INSTALL_DIR" ]; then
  mv "${TMP_DIR}/${BIN_NAME}" "${INSTALL_DIR}/${BIN_NAME}"
else
  echo "Elevating permissions to install to ${INSTALL_DIR}/${BIN_NAME}..."
  sudo mv "${TMP_DIR}/${BIN_NAME}" "${INSTALL_DIR}/${BIN_NAME}"
fi

echo "Installed Qlip to ${INSTALL_DIR}/${BIN_NAME}"
echo "Run 'qlip doctor' to verify yt-dlp and ffmpeg, or 'qlip' to start."
