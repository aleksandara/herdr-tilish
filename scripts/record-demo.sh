#!/usr/bin/env bash
set -euo pipefail

COMPOSE_FILE="scripts/demo/docker-compose.yml"
docker compose -f "$COMPOSE_FILE" up --build --abort-on-container-exit
docker compose -f "$COMPOSE_FILE" down
