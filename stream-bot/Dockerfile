FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    curl \
    ffmpeg \
    fonts-dejavu-core \
    libasound2t64 \
    libgl1 \
    libgl1-mesa-dri \
    libx11-6 \
    libxcursor1 \
    libxi6 \
    libxinerama1 \
    libxrandr2 \
    nodejs \
    npm \
    xvfb \
    && rm -rf /var/lib/apt/lists/*

# Download latest Pixel Village Linux client binary
RUN curl -fsSL -L https://github.com/gertyn230/game-releases/releases/latest/download/PixelVillage -o /usr/local/bin/PixelVillage \
    && chmod +x /usr/local/bin/PixelVillage

WORKDIR /app
COPY package.json ./
RUN npm install --omit=dev
COPY index.js ./

VOLUME ["/output"]

CMD ["node", "index.js"]
