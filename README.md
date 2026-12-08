<p align="center">
  <img src="public/app-icon.png" width="112" alt="">
</p>

<h1 align="center">3D Sage</h1>

<p align="center">
  <b>One image in. One 3D model out.</b><br>
  Makes a 3D model with textures from one image, ready for Blender. For Windows.
</p>

<p align="center">
  <a href="https://github.com/rmirabelle/3dsage/releases/latest"><img src="https://img.shields.io/github/v/release/rmirabelle/3dsage?label=Download%20for%20Windows&style=for-the-badge&color=b05cff" alt="Download the latest release for Windows"></a>
</p>

Drop an image on the window, or add one from the File menu. 3D Sage makes a `.glb` file that contains the mesh
and its textures (base color, metallic, roughness, normal and ambient occlusion). In Blender, use
File > Import > glTF 2.0.

## What you need

3D Sage runs the **Pixal3D** model on your own computer, through your own copy of **ComfyUI**. It ships no
model and no engine.

- Windows 10 or 11, and an NVIDIA GPU that can run Pixal3D in ComfyUI.
- The ComfyUI portable build for Windows (the folder that contains `python_embeded` and `ComfyUI`).
- These model files in ComfyUI's `models` folder, from the `Comfy-Org/Pixal3D`, `Comfy-Org/MoGe` and
  `Comfy-Org/BiRefNet` pages on Hugging Face:

  | Folder | File |
  | --- | --- |
  | `diffusion_models` | `pixal3d_int8_convrot.safetensors` |
  | `vae` | `trellis_2_shape_vae_bf16.safetensors` |
  | `vae` | `trellis_2_texture_vae_bf16.safetensors` |
  | `clip_vision` | `dino_v3_L_naf_fp32.safetensors` |
  | `geometry_estimation` | `moge_2_vitl_normal_fp16.safetensors` |
  | `background_removal` | `birefnet.safetensors` |

You never open the ComfyUI web page. 3D Sage starts ComfyUI hidden, uses it for the job, and stops it when you
close 3D Sage.

## How to use it

1. Start 3D Sage and drop a PNG, JPEG or WebP image on the window.
2. The first time, choose your ComfyUI folder. 3D Sage keeps it.
3. Wait for the progress bar. The first job is slower, because ComfyUI must start.
4. Click **Show in Folder**. The model has the name of the image, in `Documents\3D Sage`
   (File > Set Output Folder changes the folder).

One object on a plain background gives the best result. 3D Sage removes the background itself.

## Updates

3D Sage looks for a new version when it starts. Help > Check for Updates installs it.

## Build from source

```powershell
npm install
npm run tauri dev
```

`docs/RELEASING.md` describes the release process.
