# Bundled model notice

Crosshair Overlay includes `super-resolution-10.onnx` from the ONNX Model Zoo project, hosted at [onnxmodelzoo/super-resolution-10](https://huggingface.co/onnxmodelzoo/super-resolution-10).

- Upstream revision: `395472c`
- SHA-256: `85f36ff88cc504a24af5e0602148bc56a8aa09a58eca8c0da2756f3e8186035e`
- License: Apache-2.0, as declared by the model's Hugging Face model card; the license text is in `LICENSE-Apache-2.0.txt`.
- Model: Sub-pixel CNN Super Resolution, 3× luma enhancement. The worker converts RGB to YCbCr, resizes to 224×224, runs only the Y channel, bicubic-scales Cb/Cr, and converts back to RGB.
- Runtime: ONNX Runtime DirectML on supported hardware, with CPU fallback. Fast and Balanced modes never load the model.

This research model is optional Quality-mode processing. It can alter or invent pixels and is not a recovery of hidden scene detail. Its quality and latency vary by content; the in-repository synthetic benchmark is not evidence of improvement on all games.

## Real-ESRGAN general x4v3 ("AI Max")

`realesr-general-x4v3.onnx` is converted from `realesr-general-x4v3.pth`, release v0.2.5.0 of
[xinntao/Real-ESRGAN](https://github.com/xinntao/Real-ESRGAN), with a fixed 1x3x128x128 input.
Source SHA-256: `8dc7edb9ac80ccdc30c3a5dca6616509367f05fbc184ad95b731f05bece96292`.
Like any upscaler it can invent detail that is not there.

BSD 3-Clause License. Copyright (c) 2021, Xintao Wang. All rights reserved.

Redistribution and use in source and binary forms, with or without modification, are permitted
provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions
   and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice, this list of
   conditions and the following disclaimer in the documentation and/or other materials provided
   with the distribution.
3. Neither the name of the copyright holder nor the names of its contributors may be used to
   endorse or promote products derived from this software without specific prior written
   permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR
IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND
FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR
CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER
IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT
OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
