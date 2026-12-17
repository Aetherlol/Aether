Aether v4 install

1. Unzip over your repo (keeps your .github and android build files):
   cd ~/Aether && unzip -o ~/storage/downloads/aether-v4.zip
2. Optional: replace the bundled icons with the official Lucide files:
   sh scripts/fetch_icons.sh
3. git add -A && git commit -m "Aether v4" && git push
4. Render redeploys the relay automatically (it now serves the new tool list and image replies).
